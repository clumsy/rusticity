//! App-level tests for EKS › Clusters: registration, the console columns
//! and their labels, filter, fresh-only refresh and failure, Esc, console,
//! CLI and background tabs, then the cluster page: Cluster info from the
//! fresh read only, the tabs and the Compute second ribbon, a failed tab
//! read, Esc and Ctrl+R, console, CLI per table, bookmarks and opening a
//! cluster from its ARN. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::eks::{
    Addon, ClusterUpdate, EksCluster, EksClusterDetail, FargateProfile, Insight, NodeGroup,
    PodIdentity, VersionSupport,
};
use rusticity_core::finder::{Resource, ResourceKind};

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
    let mut terminal = Terminal::new(TestBackend::new(200, 44)).unwrap();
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
fn the_list_follows_ecs_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("EKS › Clusters"), at("ECS › Task definitions") + 1);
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
fn a_state_with_its_own_icon_has_no_dot_before_it() {
    let text = screen(&app());
    // The emoji takes two cells on screen.
    assert!(text.contains("✅") && text.contains("Active"), "{text}");
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "the icon marks the state: {text}"
    );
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
fn right_expands_a_row_and_enter_opens_the_cluster() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.eks_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Upgrade policy: Standard Support"));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.eks_state.view.as_ref().expect("the cluster page");
    assert_eq!(view.source.name, "web");
    assert_eq!(breadcrumb(&app), ["EKS", "Clusters", "web"]);
    assert_eq!(app.breadcrumbs(), "EKS > Clusters > web");
    assert!(matches!(
        app.eks_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Cluster info") && text.contains("Cluster name: web"));
    assert!(
        text.contains("Kubernetes version: …") && !text.contains("version: 1.31"),
        "nothing from the list row but its name: {text}"
    );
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

/// What the page read of `web` returns.
fn detail() -> EksClusterDetail {
    EksClusterDetail {
        cluster: cluster("web", "ACTIVE", "1.32"),
        role_arn: "arn:aws:iam::123456789012:role/eks-web".into(),
        platform_version: "eks.5".into(),
        oidc_issuer: "https://oidc.eks.us-east-2.amazonaws.com/id/ABC".into(),
        subnet_ids: vec!["subnet-1".into(), "subnet-2".into()],
        cluster_security_group_id: "sg-cluster".into(),
        endpoint_public_access: true,
        endpoint_private_access: true,
        service_ipv4_cidr: "10.100.0.0/16".into(),
        service_ipv6_cidr: "fd00::/108".into(),
        ip_family: "ipv4".into(),
        public_access_cidrs: vec!["0.0.0.0/0".into()],
        secrets_key_arns: vec!["arn:aws:kms:us-east-2:123456789012:key/k1".into()],
        deletion_protection: Some(true),
        zonal_shift: Some(false),
        remote_node_cidrs: vec!["10.50.0.0/16".into()],
        remote_pod_cidrs: vec!["10.60.0.0/16".into()],
        enabled_logs: vec!["api".into(), "controllerManager".into()],
        health_issues: vec!["VPC_NOT_FOUND: the VPC was deleted".into()],
        tags: vec![("team".into(), "web".into())],
        node_groups: Some(Ok(vec![NodeGroup {
            name: "general".into(),
            desired_size: Some(3),
            release_version: "1.32.0-20250101".into(),
            launch_template: "lt-web (2)".into(),
            status: "ACTIVE".into(),
        }])),
        fargate_profiles: Some(Ok(vec![FargateProfile {
            name: "kube-system".into(),
            namespaces: vec!["kube-system".into(), "default".into()],
            status: "CREATE_FAILED".into(),
        }])),
        addons: Some(Ok(vec![Addon {
            name: "vpc-cni".into(),
            version: "v1.19.0-eksbuild.1".into(),
            status: "UPDATING".into(),
            role_arn: "arn:aws:iam::123456789012:role/cni".into(),
            pod_identities: vec!["a-123".into()],
        }])),
        access_entries: Some(Err("AccessDeniedException: eks:ListAccessEntries".into())),
        pod_identities: Some(Ok(vec![PodIdentity {
            id: "a-123".into(),
            namespace: "kube-system".into(),
            service_account: "aws-node".into(),
            role_arn: "arn:aws:iam::123456789012:role/pod".into(),
        }])),
        insights: Some(Ok(vec![Insight {
            name: "Deprecated APIs".into(),
            status: "PASSING".into(),
            category: "UPGRADE_READINESS".into(),
            kubernetes_version: "1.33".into(),
            description: "Checks for removed APIs".into(),
            last_refresh: "2026-02-01T00:00:00Z".into(),
        }])),
        updates: Some(Ok(vec![ClusterUpdate {
            id: "upd-1".into(),
            status: "InProgress".into(),
            kind: "VersionUpdate".into(),
            created: "2026-02-01T00:00:00Z".into(),
        }])),
        ..Default::default()
    }
}

/// The page of `web`, its read finished with `result`.
async fn entered(result: Result<EksClusterDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "eks:cluster:web");
    let view = app.eks_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "EKS cluster read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn cluster_info_shows_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let names: Vec<_> = fields(
        &app.eks_state.view.as_ref().unwrap().source,
        None,
        ReadStatus::Idle,
    )
    .into_iter()
    .map(|(name, _)| name)
    .collect();
    assert_eq!(
        names,
        [
            "Cluster name",
            "Status",
            "Kubernetes version",
            "Support period",
            "Provider",
            "Cluster health issues",
            "API server endpoint",
            "OpenID Connect provider URL",
            "Certificate authority",
            "Cluster IAM role ARN",
            "Cluster ARN",
            "Platform version",
            "Created",
            "EKS Auto Mode",
            "Upgrade policy",
            "Secrets encryption",
            "Deletion protection",
            "ARC zonal shift",
            "Control plane scaling tier",
            "VPC",
            "Subnets",
            "Cluster security group",
            "Additional security groups",
            "API server endpoint access",
            "Cluster IP address family",
            "Service IPv4 range",
            "Service IPv6 range",
            "Public access source allowlist",
            "Remote node networks",
            "Remote pod networks",
            "Cluster authentication mode",
            "Control plane logging",
            "Kubernetes control plane location",
        ]
    );
    let text = screen(&app);
    for field in [
        "Kubernetes version: 1.32",
        "Active",
        "Platform version: eks.5",
        "Cluster IAM role ARN: arn:aws:iam::123456789012:role/eks-web",
        "Subnets: subnet-1, subnet-2",
        "API server endpoint access: Public and private",
        "Service IPv4 range: 10.100.0.0/16",
        "Additional security groups: -",
        "Cluster health issues: VPC_NOT_FOUND: the VPC was deleted",
        "Deletion protection: Enabled",
        "ARC zonal shift: Disabled",
        "Cluster IP address family: IPv4",
        "Service IPv6 range: fd00::/108",
        "Public access source allowlist: 0.0.0.0/0",
        "Remote node networks: 10.50.0.0/16",
        "Control plane logging: API server, Controller manager",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
}

#[tokio::test]
async fn tabs_and_the_compute_ribbon_show_their_own_tables() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    for tab in [
        "Compute",
        "Add-ons",
        "Access",
        "Upgrade insights",
        "Update history",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}: {text}");
    }
    assert!(text.contains("Node groups") && text.contains("Fargate profiles"));
    assert!(
        text.contains("general") && text.contains("lt-web (2)"),
        "{text}"
    );
    assert!(screen(&app).contains("f/F next / previous table"));

    press(&mut app, KeyCode::Char('f'));
    let text = screen(&app);
    assert!(text.contains("kube-system, default") && text.contains("Create failed"));
    // A failure does not wait; the states in between do.
    assert_eq!(state("CREATE_FAILED"), "Create failed");
    assert_eq!(state("DEGRADED"), "Degraded");
    assert_eq!(state("UPDATING"), "⏳ Updating");
    assert_eq!(state("ACTIVE"), "✅ Active");

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("vpc-cni") && text.contains("Updating"),
        "{text}"
    );

    // Access: its own read failed, and only its table says so.
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("eks:ListAccessEntries"), "{text}");
    assert!(text.contains("Kubernetes version: 1.32"), "the page stays");

    // The ribbon of Access holds the Pod Identity associations.
    press(&mut app, KeyCode::Char('f'));
    let text = screen(&app);
    assert!(
        text.contains("a-123") && text.contains("aws-node") && text.contains("role/pod"),
        "{text}"
    );

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Deprecated APIs") && text.contains("Passing") && text.contains("1.33"),
        "{text}"
    );

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("upd-1") && text.contains("In progress"),
        "{text}"
    );
    assert!(text.contains("Version update"));

    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team"));
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.eks_state.view.as_ref().unwrap().tab, Tab::Compute);
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDeniedException: eks:DescribeCluster".into())).await;
    let text = screen(&app);
    assert!(text.contains("eks:DescribeCluster"), "{text}");
    assert!(text.contains("Kubernetes version: unavailable"));
    assert!(!text.contains("general"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    let view = app.eks_state.view.as_ref().unwrap();
    assert!(
        view.node_groups.rows.items.is_empty(),
        "nothing older shows"
    );
    assert!(matches!(
        app.eks_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc);
    assert!(app.eks_state.view.is_some(), "Esc cancels the read first");
    press(&mut app, KeyCode::Esc);
    assert!(app.eks_state.view.is_none());
    assert_eq!(names(&app), ["batch", "web"], "the list keeps its rows");
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_cluster_and_each_table() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/eks/home?region=us-east-2#/clusters/web"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:eks:us-east-2:123456789012:cluster/web")
    );
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(
        line(&app).starts_with("aws eks list-nodegroups"),
        "{}",
        line(&app)
    );
    assert!(line(&app).contains("web"));
    press(&mut app, KeyCode::Char('f'));
    assert!(line(&app).starts_with("aws eks list-fargate-profiles"));
    for expected in [
        "aws eks list-addons",
        "aws eks list-access-entries",
        "aws eks list-insights",
        "aws eks list-updates",
        "aws eks describe-cluster",
    ] {
        press(&mut app, KeyCode::Tab);
        assert!(line(&app).starts_with(expected), "{}", line(&app));
        if expected.ends_with("access-entries") {
            press(&mut app, KeyCode::Char('f'));
            assert!(line(&app).starts_with("aws eks list-pod-identity-associations"));
            press(&mut app, KeyCode::Char('f'));
        }
    }
}

#[tokio::test]
async fn clusters_are_bookmarkable_and_have_no_related_hint() {
    let app = self::app();
    assert!(crate::bookmarks::available(&app), "a selected cluster");
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        (selected.kind, selected.id.as_str()),
        (ResourceKind::EksCluster, "batch")
    );
    assert!(!crate::finder::State::related_available(&app));
    assert!(!screen(&app).contains("^l related"));
    let page = entered(Ok(detail())).await;
    assert!(crate::bookmarks::available(&page), "the entered cluster");
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:eks:us-east-2:123456789012:cluster/web";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::EksCluster, "web")
    );
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::EksClusters);
    assert_eq!(app.eks_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.eks_state;
    state
        .drive(&scope, "EKS clusters read", async {
            Ok(vec![
                cluster("batch", "ACTIVE", "1.31"),
                cluster("web", "ACTIVE", "1.31"),
            ])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "EKS clusters read", std::future::pending())
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.eks_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(app.eks_state.list.rows.items.len(), 1, "only its row");
}
