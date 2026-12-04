//! App-level tests for EKS › Clusters: registration, the console columns
//! and their labels, filter, fresh-only refresh and failure, Esc, console,
//! CLI and background tabs. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::eks::{EksCluster, VersionSupport};

fn cluster(name: &str, status: &str, version: &str) -> EksCluster {
    EksCluster {
        name: name.into(),
        arn: format!("arn:aws:eks:us-east-2:123456789012:cluster/{name}"),
        status: status.into(),
        version: version.into(),
        support_type: "EXTENDED".into(),
        endpoint: format!("https://{name}.gr7.us-east-2.eks.amazonaws.com"),
        created: "2026-01-01T00:00:00Z".into(),
        certificate_authority: "LS0tLS1CRUdJTg==".into(),
        auto_mode: Some(true),
        vpc_id: "vpc-1".into(),
        authentication_mode: "API_AND_CONFIG_MAP".into(),
        scaling_tier: "tier-xl".into(),
        support: Some(VersionSupport {
            status: "STANDARD_SUPPORT".into(),
            end_of_standard: "2026-11-23".into(),
            end_of_extended: "2027-11-23".into(),
        }),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::EksClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.eks_state.list.rows.items = vec![
        cluster("web", "ACTIVE", "1.31"),
        EksCluster {
            support_type: "STANDARD".into(),
            connector_provider: "EKS_ANYWHERE".into(),
            auto_mode: None,
            support: Some(VersionSupport {
                status: "EXTENDED_SUPPORT".into(),
                end_of_standard: "2025-03-24".into(),
                end_of_extended: "2026-03-24".into(),
            }),
            ..cluster("batch", "UPDATING", "1.29")
        },
    ]
    .into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn names(app: &App) -> Vec<String> {
    app.eks_state
        .list
        .filtered()
        .iter()
        .map(|c| c.name.clone())
        .collect()
}

fn cell(column: &str, cluster: &EksCluster) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(cluster))
}

#[test]
fn the_list_follows_ecr_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("EKS › Clusters"), at("ECR › Repositories") + 1);
    assert_eq!(Service::EksClusters.name(), "EKS › Clusters");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "EKS".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::EksClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "EKS > Clusters");
}

#[test]
fn clusters_show_the_console_columns_by_name() {
    let app = app();
    let columns: Vec<_> = crate::preferences::bindings::model_for(&app, Service::EksClusters)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    let console = [
        "Cluster name",
        "Cluster ARN",
        "API server endpoint",
        "Status",
        "Kubernetes version",
        "Support period",
        "Upgrade policy",
        "Created",
        "Certificate authority",
        "Provider",
        "EKS Auto Mode",
        "VPC ID",
        "Cluster authentication mode",
        "Control plane scaling tier",
        "Kubernetes control plane location",
    ];
    assert_eq!(columns, console, "the console columns, in console order");
    assert_eq!(
        app.eks_state.list.visible, console,
        "all shown, as the console"
    );
    assert_eq!(names(&app), ["batch", "web"]);
    let text = screen(&app);
    assert!(
        text.contains("Clusters (2)") && text.contains("Cluster name ↑"),
        "{text}"
    );
    // Wider than the screen: the later columns are a Shift+Right away.
    assert!(
        text.contains(" »") && text.contains("⇧←→ columns"),
        "{text}"
    );

    let web = &app.eks_state.list.rows.items[0];
    let batch = &app.eks_state.list.rows.items[1];
    for (column, cluster, expected) in [
        ("Status", web, "✅ Active"),
        ("Status", batch, "⏳ Updating"),
        ("Support period", web, "Standard support until 2026-11-23"),
        ("Support period", batch, "Extended support until 2026-03-24"),
        ("Upgrade policy", web, "Extended Support"),
        ("Upgrade policy", batch, "Standard Support"),
        ("Created", web, "2026-01-01 00:00:00 (UTC)"),
        ("Provider", web, "EKS"),
        ("Provider", batch, "EKS Anywhere"),
        ("EKS Auto Mode", web, "Enabled"),
        ("EKS Auto Mode", batch, "-"),
        ("Cluster authentication mode", web, "EKS API and ConfigMap"),
        ("Control plane scaling tier", web, "XL"),
        ("Kubernetes control plane location", web, "AWS Cloud"),
        ("Kubernetes control plane location", batch, "-"),
    ] {
        assert_eq!(
            cell(column, cluster),
            expected,
            "{column} of {}",
            cluster.name
        );
    }
}

#[test]
fn cells_read_only_what_the_api_returned() {
    let empty = EksCluster::default();
    assert_eq!(cell("Status", &empty), "-");
    assert_eq!(
        cell("Support period", &empty),
        "Unavailable",
        "versions not read"
    );
    assert_eq!(
        cell("Provider", &empty),
        "EKS",
        "no connector: an EKS cluster"
    );
    for column in [
        "API server endpoint",
        "Created",
        "Certificate authority",
        "EKS Auto Mode",
        "VPC ID",
        "Cluster authentication mode",
        "Control plane scaling tier",
    ] {
        assert_eq!(cell(column, &empty), "-", "{column}");
    }
    let outposts = EksCluster {
        on_outposts: true,
        scaling_tier: "standard".into(),
        authentication_mode: "CONFIG_MAP".into(),
        auto_mode: Some(false),
        ..Default::default()
    };
    assert_eq!(
        cell("Kubernetes control plane location", &outposts),
        "AWS Outposts"
    );
    assert_eq!(cell("Control plane scaling tier", &outposts), "Standard");
    assert_eq!(cell("Cluster authentication mode", &outposts), "ConfigMap");
    assert_eq!(cell("EKS Auto Mode", &outposts), "Disabled");
    let failed = EksCluster {
        status: "FAILED".into(),
        support: Some(VersionSupport {
            status: "UNSUPPORTED".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(cell("Status", &failed), "Failed");
    let updating = EksCluster {
        status: "UPDATING".into(),
        ..Default::default()
    };
    assert_eq!(cell("Status", &updating), "⏳ Updating");
    assert_eq!(cell("Support period", &failed), "Unsupported");
    use ratatui::style::Color;
    assert_eq!(crate::vpc::list::style("Failed").fg, Some(Color::Red));
    assert_eq!(crate::vpc::list::style("✅ Active").fg, Some(Color::Green));
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "anywhere".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(names(&app), ["batch"]);
    app.eks_state.list.rows.filter = "1.31".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.eks_state.list.rows.items.is_empty());
    assert!(matches!(
        app.eks_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.eks_state;
    state
        .drive(&scope, "EKS clusters read", async {
            Err(anyhow::anyhow!("AccessDeniedException: eks:ListClusters"))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "EKS clusters read", std::future::pending())
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("eks:ListClusters") && !text.contains("batch"),
        "{text}"
    );
}

#[test]
fn a_refresh_keeps_the_title_headers_read_time_and_version_in_place() {
    let mut app = app();
    app.tabs.push(crate::app::Tab {
        id: crate::tab_runtime::TabId::new(),
        service: Service::EksClusters,
        title: "EKS › Clusters".into(),
        breadcrumb: "EKS › Clusters".into(),
    });
    crate::tab_runtime::sync_active(&mut app);
    app.eks_state.list.rows.items = vec![cluster("web", "ACTIVE", "1.31")].into();
    mark_loaded(&mut app);
    let line = |text: &str, needle: &str| {
        text.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no {needle}: {text}"))
            .to_string()
    };
    let before = screen(&app);
    assert!(line(&before, "─ Clusters (").contains("─ Clusters (1) ─"));
    app.handle_action(Action::Refresh);
    let after = screen(&app);
    assert!(
        line(&after, "─ Clusters (").contains("─ Clusters (_) ─"),
        "{after}"
    );
    assert_eq!(
        line(&after, "Cluster name"),
        line(&before, "Cluster name"),
        "the headers hold still"
    );
    let header = line(&after, "Profile:");
    assert!(header.ends_with("Last read: ____-__-__ __:__:__ (UTC)"));
    assert_eq!(
        header.chars().count(),
        line(&before, "Profile:").chars().count()
    );
    let bar = line(&after, "NORMAL");
    assert!(bar.contains("Loading clusters") && bar.contains("RUSTICITY v"));
    let column = |l: &str| l[..l.find("RUSTICITY").unwrap()].chars().count();
    assert_eq!(
        column(&bar),
        column(&line(&before, "NORMAL")),
        "the version stays where it was"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.eks_state.load_status(), ReadStatus::Failed);
    assert!(app
        .eks_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn right_expands_a_row_and_clusters_are_not_bookmarkable() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.eks_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Upgrade policy: Standard Support"));
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/eks/home?region=us-east-2#/clusters"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:eks:us-east-2:123456789012:cluster/batch")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws eks list-clusters "), "{line}");
    assert!(!line.contains("web"), "never the highlighted row: {line}");
}
