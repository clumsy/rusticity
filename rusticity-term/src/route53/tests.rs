//! App-level tests for Route 53 › Hosted zones: registration, the console
//! columns, names as the console shows them, fresh-only refresh and failure,
//! Esc, console, CLI, then the zone page: Hosted zone details from the fresh
//! read only, the Records columns and order, a failed tab read, Esc and
//! Ctrl+R, console and CLI per tab with no Region, bookmarks, event history
//! and opening a zone from its ARN. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::route53::Alias;

fn zone(id: &str, name: &str) -> HostedZone {
    HostedZone {
        id: id.into(),
        arn: format!("arn:aws:route53:::hostedzone/{id}"),
        name: name.into(),
        tier: "STANDARD".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::Route53HostedZones;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.route53_state.list.rows.items = vec![
        HostedZone {
            comment: "Web team".into(),
            record_count: Some(7),
            tier: "ADVANCED".into(),
            change_history: "ENABLED".into(),
            ..zone("Z1", "web.example.")
        },
        HostedZone {
            private: true,
            record_count: Some(3),
            linked_service: "servicediscovery.amazonaws.com".into(),
            ..zone("Z3", "svc.internal.")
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
    let mut terminal = Terminal::new(TestBackend::new(220, 30)).unwrap();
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

fn ids(app: &App) -> Vec<String> {
    app.route53_state
        .list
        .filtered()
        .iter()
        .map(|z| z.id.clone())
        .collect()
}

/// The cell of `column` in `spec` for `row`, as the table shows it.
fn shown<T>(spec: Spec<T>, column: &str, row: &T) -> String {
    let (_, read) = spec.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(row))
}

#[test]
fn the_list_follows_resource_explorer_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Route 53 › Hosted zones"),
        at("Resource Explorer › Resources") + 1
    );
    assert_eq!(at("S3 › Buckets"), at("Route 53 › Hosted zones") + 1);
    assert_eq!(
        Service::Route53HostedZones.name(),
        "Route 53 › Hosted zones"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "Route 53".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::Route53HostedZones);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "Route 53 > Hosted zones");
}

#[test]
fn zones_show_the_console_columns_by_name() {
    let app = app();
    let columns: Vec<_> =
        crate::preferences::bindings::model_for(&app, Service::Route53HostedZones)
            .columns()
            .map(|c| c.id.to_string())
            .collect();
    let console = [
        "Hosted zone name",
        "Type",
        "Created by",
        "Record count",
        "Description",
        "Hosted zone ID",
        "Tier",
    ];
    assert_eq!(columns, console, "the console columns, in console order");
    assert_eq!(app.route53_state.list.visible, console, "all shown");
    assert_eq!(ids(&app), ["Z3", "Z1"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Hosted zones (2)") && text.contains("Hosted zone name ↑"),
        "{text}"
    );
    assert!(
        text.contains("web.example") && !text.contains("web.example."),
        "{text}"
    );

    let web = &app.route53_state.list.rows.items[0];
    let svc = &app.route53_state.list.rows.items[1];
    for (column, zone, expected) in [
        ("Hosted zone name", web, "web.example"),
        ("Type", web, "Public"),
        ("Type", svc, "Private"),
        ("Created by", web, "Route 53"),
        ("Created by", svc, "servicediscovery.amazonaws.com"),
        ("Record count", web, "7"),
        ("Description", web, "Web team"),
        ("Description", svc, "-"),
        ("Hosted zone ID", svc, "Z3"),
        ("Tier", web, "Advanced"),
        ("Tier", svc, "Standard"),
    ] {
        assert_eq!(
            shown(COLUMNS, column, zone),
            expected,
            "{column} of {}",
            zone.id
        );
    }
    // Not returned: not claimed.
    let unread = HostedZone::default();
    for column in ["Record count", "Tier"] {
        assert_eq!(shown(COLUMNS, column, &unread), "-", "{column}");
    }
}

#[test]
fn names_drop_the_trailing_dot_and_decode_octal_escapes() {
    for (raw, shown) in [
        ("example.com.", "example.com"),
        ("example.com", "example.com"),
        (r"\052.example.com.", "*.example.com"),
        (r"a\100b.example.", "a@b.example"),
        (r"\303\251t\303\251.example.", "été.example"),
        // Not an octal escape, or past a byte: kept as written.
        (r"a\08.example.", r"a\08.example"),
        (r"a\400.example.", r"a\400.example"),
        (r"tail\05", r"tail\05"),
        (".", ""),
    ] {
        assert_eq!(zone_name(raw), shown, "{raw}");
    }
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "servicediscovery".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(ids(&app), ["Z3"]);
    app.route53_state.list.rows.filter = "advanced".into();
    assert_eq!(ids(&app), ["Z1"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.route53_state.list.rows.items.is_empty());
    assert!(matches!(
        app.route53_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.route53_state;
    state
        .drive(&scope, "Route 53 hosted zones read", async {
            Err(anyhow::anyhow!("AccessDenied: route53:ListHostedZones"))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "Route 53 hosted zones read", std::future::pending())
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("route53:ListHostedZones") && !text.contains("web.example"),
        "{text}"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.route53_state.load_status(), ReadStatus::Failed);
    assert!(app
        .route53_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list_and_name_no_region() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://console.aws.amazon.com/route53/v2/hostedzones"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:route53:::hostedzone/Z3")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws route53 list-hosted-zones "), "{line}");
    assert!(!line.contains("--region"), "global: {line}");
    assert!(!line.contains("Z1"), "never the highlighted row: {line}");
}

#[test]
fn enter_opens_the_zone_by_name_with_nothing_from_the_list_but_its_identity() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.route53_state.view.as_ref().expect("the zone page");
    assert_eq!(view.source.id, "Z1");
    assert_eq!(
        breadcrumb(&app),
        ["Route 53", "Hosted zones", "web.example"]
    );
    assert_eq!(app.breadcrumbs(), "Route 53 > Hosted zones > web.example");
    assert!(matches!(
        app.route53_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(
        text.contains("Hosted zone details")
            && text.contains("Hosted zone name: web.example")
            && text.contains("Hosted zone ID: Z1"),
        "{text}"
    );
    assert!(
        text.contains("Description: …") && !text.contains("Web team"),
        "nothing from the list row but its name and ID: {text}"
    );
    assert!(text.contains("Records (_)") && !text.contains("No records"));
    assert!(text.contains("Hosted zone tags"), "{text}");
    assert!(text.contains("DNSSEC signing: …"), "{text}");
}

fn record(name: &str, kind: &str) -> Record {
    Record {
        name: name.into(),
        kind: kind.into(),
        ttl: Some(300),
        ..Default::default()
    }
}

/// What the page read of `web.example` returns, its records out of order.
fn detail() -> HostedZoneDetail {
    HostedZoneDetail {
        zone: HostedZone {
            comment: "Web team".into(),
            record_count: Some(5),
            tier: "ADVANCED".into(),
            change_history: "ENABLED".into(),
            ..zone("Z1", "web.example.")
        },
        name_servers: vec!["ns-1.awsdns-01.com".into(), "ns-2.awsdns-02.org".into()],
        delegation_set_id: "N1".into(),
        vpcs: vec![],
        dnssec: Ok("SIGNING".into()),
        query_logs: Ok(vec!["arn:aws:logs:us-east-1:1:log-group:/r53".into()]),
        records: Some(Ok(vec![
            Record {
                values: vec!["192.0.2.10".into()],
                routing: Routing::Weighted(10),
                health_check: "hc-1".into(),
                id: "blue".into(),
                ..record("www.web.example.", "A")
            },
            Record {
                values: vec!["ns-1.awsdns-01.com.".into(), "ns-2.awsdns-02.org.".into()],
                ttl: Some(172800),
                ..record("web.example.", "NS")
            },
            Record {
                values: vec!["ns-1.awsdns-01.com. hostmaster. 1 7200 900 1209600 86400".into()],
                ttl: Some(900),
                ..record("web.example.", "SOA")
            },
            Record {
                alias: Some(Alias {
                    dns_name: "dualstack.web-1.us-east-1.elb.amazonaws.com.".into(),
                    evaluate_target_health: true,
                }),
                ttl: None,
                routing: Routing::Latency("us-east-1".into()),
                id: "east".into(),
                ..record("api.web.example.", "A")
            },
            Record {
                values: vec!["192.0.2.20".into()],
                routing: Routing::Failover("SECONDARY".into()),
                id: "backup".into(),
                ..record(r"\052.web.example.", "A")
            },
        ])),
        tags: Some(Ok(vec![("team".into(), "web".into())])),
    }
}

/// The page of `web.example`, its read finished with `result`.
async fn entered(result: Result<HostedZoneDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "route53:hostedzone:Z1");
    let view = app.route53_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Route 53 hosted zone read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn hosted_zone_details_show_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let ready = ReadStatus::Ready { at: None };
    let names = |source: &HostedZone, detail: &HostedZoneDetail| -> Vec<&'static str> {
        fields(source, Some(detail), ready)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    };
    let source = &app.route53_state.view.as_ref().unwrap().source;
    assert_eq!(
        names(source, &detail()),
        [
            "Hosted zone name",
            "Hosted zone ID",
            "Description",
            "Type",
            "Name servers",
            "Delegation set ID",
            "Caller reference",
            "Record count",
            "Tier",
            "Change history",
            "DNSSEC signing",
            "Query logging",
        ]
    );
    let text = screen(&app);
    for field in [
        "Description: Web team",
        "Type: Public hosted zone",
        "Name servers: ns-1.awsdns-01.com, ns-2.awsdns-02.org",
        "Record count: 5",
        "Tier: Advanced",
        "Change history: Enabled",
        "Delegation set ID: N1",
        "DNSSEC signing: Signing",
        "Query logging: arn:aws:logs:us-east-1:1:log-group:/r53",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }

    // A private zone has no name servers, and says whether it falls back to
    // public DNS.
    let private = HostedZone {
        private: true,
        ..zone("Z3", "svc.internal.")
    };
    let detail = HostedZoneDetail {
        zone: HostedZone {
            public_dns_fallback: "ENABLING".into(),
            ..private.clone()
        },
        ..Default::default()
    };
    assert_eq!(
        names(&private, &detail),
        [
            "Hosted zone name",
            "Hosted zone ID",
            "Description",
            "Type",
            "Delegation set ID",
            "Associated VPCs",
            "Caller reference",
            "Record count",
            "Tier",
            "Change history",
            "Public DNS fallback",
        ]
    );
    let values: Vec<String> = fields(&private, Some(&detail), ready)
        .into_iter()
        .map(|(_, value)| value)
        .collect();
    assert_eq!(values[3], "Private hosted zone");
    assert_eq!(values[9], "-", "Change history not returned: not claimed");
    assert_eq!(values[10], "Enabling");
}

#[tokio::test]
async fn records_show_in_api_order_with_the_console_cells() {
    let mut app = entered(Ok(detail())).await;
    let view = app.route53_state.view.as_ref().unwrap();
    let (all, visible) = view.records.ids();
    assert_eq!(
        all,
        [
            "Record name",
            "Type",
            "Routing policy",
            "Differentiator",
            "Alias",
            "Value/Route traffic to",
            "TTL (seconds)",
            "Health check",
            "Evaluate target health",
            "Record ID",
        ]
    );
    assert!(
        !visible.contains(&"Routing policy") && !visible.contains(&"Differentiator"),
        "shown only once chosen, as in the console: {visible:?}"
    );
    assert_eq!(visible.len(), 8);

    // The apex first, then the names under it, label by label; a name keeps
    // the order of its types.
    let order: Vec<(String, String)> = view
        .records
        .filtered()
        .iter()
        .map(|r| (zone_name(&r.name), r.kind.clone()))
        .collect();
    let order: Vec<(&str, &str)> = order
        .iter()
        .map(|(n, k)| (n.as_str(), k.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            ("web.example", "NS"),
            ("web.example", "SOA"),
            ("*.web.example", "A"),
            ("api.web.example", "A"),
            ("www.web.example", "A"),
        ]
    );

    let records = detail().records.unwrap().unwrap();
    let (weighted, ns, alias, failover) = (&records[0], &records[1], &records[3], &records[4]);
    for (column, row, expected) in [
        ("Record name", failover, "*.web.example"),
        ("Routing policy", ns, "Simple"),
        ("Differentiator", ns, "-"),
        ("Alias", ns, "No"),
        (
            "Value/Route traffic to",
            ns,
            "ns-1.awsdns-01.com, ns-2.awsdns-02.org",
        ),
        ("TTL (seconds)", ns, "172800"),
        ("Health check", ns, "-"),
        ("Evaluate target health", ns, "-"),
        ("Record ID", ns, "-"),
        ("Routing policy", weighted, "Weighted"),
        ("Differentiator", weighted, "10"),
        ("Health check", weighted, "hc-1"),
        ("Record ID", weighted, "blue"),
        ("Routing policy", alias, "Latency"),
        ("Differentiator", alias, "us-east-1"),
        ("Alias", alias, "Yes"),
        (
            "Value/Route traffic to",
            alias,
            "dualstack.web-1.us-east-1.elb.amazonaws.com",
        ),
        ("TTL (seconds)", alias, "-"),
        ("Evaluate target health", alias, "Yes"),
        ("Routing policy", failover, "Failover"),
        ("Differentiator", failover, "Secondary"),
    ] {
        assert_eq!(
            shown(RECORD_COLUMNS, column, row),
            expected,
            "{column} of {}",
            row.name
        );
    }
    let text = screen(&app);
    assert!(text.contains("Records (5)"), "{text}");
    assert!(text.contains("dualstack.web-1.us-east-1.elb.amazonaws.com"));

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.route53_state.view.as_ref().unwrap().tab, Tab::Records);
}

#[test]
fn every_routing_policy_names_its_differentiator() {
    let with = |routing: Routing| Record {
        routing,
        ..record("a.example.", "A")
    };
    let geo = |continent: &str, country: &str, subdivision: &str| {
        with(Routing::Geolocation {
            continent: continent.into(),
            country: country.into(),
            subdivision: subdivision.into(),
        })
    };
    for (row, policy, differentiator) in [
        (with(Routing::Simple), "Simple", "-"),
        (with(Routing::Weighted(0)), "Weighted", "0"),
        (
            with(Routing::Latency("eu-west-1".into())),
            "Latency",
            "eu-west-1",
        ),
        (
            with(Routing::Failover("PRIMARY".into())),
            "Failover",
            "Primary",
        ),
        (geo("", "*", ""), "Geolocation", "Default"),
        (geo("EU", "", ""), "Geolocation", "EU"),
        (geo("", "DE", ""), "Geolocation", "DE"),
        (geo("", "US", "CA"), "Geolocation", "US-CA"),
        (
            with(Routing::Geoproximity("49.22, -74.01".into())),
            "Geoproximity",
            "49.22, -74.01",
        ),
        (with(Routing::MultivalueAnswer), "Multivalue answer", "-"),
        (
            with(Routing::IpBased("office".into())),
            "IP-based",
            "office",
        ),
    ] {
        assert_eq!(shown(RECORD_COLUMNS, "Routing policy", &row), policy);
        assert_eq!(
            shown(RECORD_COLUMNS, "Differentiator", &row),
            differentiator,
            "{policy}"
        );
    }
}

#[tokio::test]
async fn a_failed_tab_read_shows_its_error_only_on_its_tab() {
    let app = entered(Ok(HostedZoneDetail {
        records: Some(Err("Route 53 ListResourceRecordSets: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListResourceRecordSets"), "{text}");
    assert!(text.contains("Record count: 5"), "the page stays: {text}");
    let mut app = app;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        !text.contains("ListResourceRecordSets") && text.contains("team"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDenied: route53:GetHostedZone".into())).await;
    let text = screen(&app);
    assert!(text.contains("route53:GetHostedZone"), "{text}");
    assert!(text.contains("Tier: unavailable"), "{text}");
    assert!(!text.contains("dualstack"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    let view = app.route53_state.view.as_ref().unwrap();
    assert!(view.records.rows.items.is_empty(), "nothing older shows");
    assert!(view.tags.rows.items.is_empty());
    assert!(matches!(
        app.route53_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc);
    assert!(
        app.route53_state.view.is_some(),
        "Esc cancels the read first"
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.route53_state.view.is_none());
    assert_eq!(ids(&app), ["Z3", "Z1"], "the list keeps its rows");
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_zone_and_each_tab_with_no_region() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://console.aws.amazon.com/route53/v2/hostedzones#ListRecordSets/Z1"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:route53:::hostedzone/Z1")
    );
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let records = line(&app);
    assert!(
        records.starts_with("aws route53 list-resource-record-sets")
            && records.contains(r#""HostedZoneId":"Z1""#)
            && !records.contains("--region"),
        "{records}"
    );
    press(&mut app, KeyCode::Tab);
    let tags = line(&app);
    assert!(
        tags.starts_with("aws route53 list-tags-for-resource")
            && tags.contains(r#""ResourceId":"Z1""#)
            && tags.contains(r#""ResourceType":"hostedzone""#)
            && !tags.contains("--region"),
        "{tags}"
    );
}

#[tokio::test]
async fn zones_are_bookmarkable_global_targets_of_event_history() {
    let app = self::app();
    assert!(crate::bookmarks::available(&app), "a selected zone");
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.region.as_str()
        ),
        (ResourceKind::HostedZone, "Z3", "svc.internal", "global")
    );
    assert!(!crate::finder::State::related_available(&app));
    assert!(!screen(&app).contains("^l related"));
    // Route 53 records its events in US East (N. Virginia).
    let (label, names, region) = crate::cloudtrail::history::target(&app).unwrap();
    assert_eq!(label, "Hosted zone Z3 (svc.internal)");
    assert_eq!(names, ["Z3", "arn:aws:route53:::hostedzone/Z3"]);
    assert_eq!(region, "us-east-1");

    let page = entered(Ok(detail())).await;
    assert!(crate::bookmarks::available(&page), "the entered zone");
    let selected = crate::finder::related::selected(&page).unwrap();
    assert_eq!(selected.id, "Z1");
}

#[tokio::test]
async fn a_zone_arn_opens_that_zone_among_namesakes_once_the_list_is_in() {
    let arn = "arn:aws:route53:::hostedzone/Z2";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str(), target.region.as_str()),
        (ResourceKind::HostedZone, "Z2", "")
    );
    // A health check is not a zone.
    let check = Resource::from_arn("arn:aws:route53:::healthcheck/abc").unwrap();
    assert_eq!(check.kind, ResourceKind::Reference);

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::Route53HostedZones);
    assert_eq!(app.aws.config.region, "us-east-2", "no Region switch");
    assert_eq!(app.route53_state.pending.as_deref(), Some("Z2"));
    let scope = scope(&app);
    let state = &mut app.route53_state;
    // Zones may share a name: the ID picks one.
    state
        .drive(&scope, "Route 53 hosted zones read", async {
            Ok(vec![zone("Z1", "web.example."), zone("Z2", "web.example.")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "Route 53 hosted zones read", std::future::pending())
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.route53_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "Z2");
    assert_eq!(app.route53_state.list.rows.items.len(), 1, "only its row");
}
