//! App-level tests for CloudFront › Distributions: registration, the
//! console columns, filter, fresh-only refresh and failure, Esc, console, CLI
//! and the row expansion; then the distribution page: Details from the fresh
//! read only, the Origins, Behaviors, Error pages and Tags tabs, a failed
//! tags or page read, Esc, console, CLI, bookmarks, Event history, Config
//! and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::cloudfront::{Invalidation, OriginGroup};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::Distribution;

fn distribution(id: &str) -> Distribution {
    Distribution {
        id: id.into(),
        arn: format!("arn:aws:cloudfront::123456789012:distribution/{id}"),
        domain_name: format!("{}.cloudfront.net", id.to_lowercase()),
        origins: vec!["origin.example.com".into()],
        status: "Deployed".into(),
        enabled: true,
        last_modified: "2026-12-01 10:00:00 (UTC)".into(),
        price_class: "PriceClass_All".into(),
        http_version: "http2".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CloudFrontDistributions;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.cloudfront_state.list.rows.items = vec![
        Distribution {
            comment: "Web site".into(),
            aliases: vec!["www.example.com".into(), "example.com".into()],
            origins: vec![
                "site.s3.us-east-1.amazonaws.com".into(),
                "api.example.com".into(),
            ],
            status: "InProgress".into(),
            price_class: "PriceClass_100".into(),
            http_version: "http2and3".into(),
            ipv6: true,
            certificate: "arn:aws:acm:us-east-1:123456789012:certificate/c1".into(),
            web_acl: "arn:aws:wafv2:us-east-1:123456789012:global/webacl/web/1".into(),
            ..distribution("E2WEB")
        },
        Distribution {
            enabled: false,
            staging: true,
            ..distribution("E1STG")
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

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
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
    app.cloudfront_state
        .list
        .filtered()
        .iter()
        .map(|d| d.id.clone())
        .collect()
}

fn cell(column: &str, distribution: &Distribution) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(distribution))
}

#[test]
fn the_list_follows_cloudformation_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CloudFront › Distributions"),
        at("CloudFormation › Stacks") + 1
    );
    assert_eq!(
        Service::CloudFrontDistributions.name(),
        "CloudFront › Distributions"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "distributions".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CloudFrontDistributions);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "CloudFront > Distributions");
}

#[test]
fn distributions_show_the_console_columns_by_id() {
    let app = app();
    let columns: Vec<_> =
        crate::preferences::bindings::model_for(&app, Service::CloudFrontDistributions)
            .columns()
            .map(|c| c.id.to_string())
            .collect();
    assert_eq!(
        columns,
        [
            "ID",
            "Description",
            "Domain name",
            "Alternate domain names",
            "Origins",
            "Status",
            "Last modified",
            "ARN",
            "Price class",
            "HTTP version",
            "IPv6",
            "Custom SSL certificate",
            "Web ACL",
            "Staging",
            "Security policy",
            "Connection mode",
            "Anycast IP list",
        ],
        "every column, the console seven first"
    );
    assert_eq!(
        app.cloudfront_state.list.visible, SHOWN,
        "the console seven"
    );
    assert_eq!(ids(&app), ["E1STG", "E2WEB"]);
    let text = screen(&app);
    assert!(
        text.contains("Distributions (2)") && text.contains("ID ↑"),
        "{text}"
    );
    assert!(text.contains("www.example.com, example.com"), "{text}");
    assert!(!text.contains("PriceClass"), "price class is hidden");

    let web = &app.cloudfront_state.list.rows.items[0];
    let staging = &app.cloudfront_state.list.rows.items[1];
    for (column, distribution, expected) in [
        ("Status", web, "Enabled"),
        ("Status", staging, "Disabled"),
        ("Last modified", web, "Deploying"),
        ("Last modified", staging, "2026-12-01 10:00:00 (UTC)"),
        (
            "Origins",
            web,
            "site.s3.us-east-1.amazonaws.com, api.example.com",
        ),
        ("Alternate domain names", staging, "-"),
        ("Description", staging, "-"),
        ("Price class", web, "Use only North America and Europe"),
        (
            "Price class",
            staging,
            "Use all edge locations (best performance)",
        ),
        ("HTTP version", web, "HTTP/2 and HTTP/3"),
        ("HTTP version", staging, "HTTP/2"),
        ("IPv6", web, "Enabled"),
        ("IPv6", staging, "Disabled"),
        (
            "Custom SSL certificate",
            web,
            "arn:aws:acm:us-east-1:123456789012:certificate/c1",
        ),
        ("Custom SSL certificate", staging, "-"),
        ("Staging", web, "No"),
        ("Staging", staging, "Yes"),
    ] {
        assert_eq!(
            cell(column, distribution),
            expected,
            "{column} of {}",
            distribution.id
        );
    }
    let unread = Distribution::default();
    for column in ["Status", "IPv6", "Staging", "Last modified", "Price class"] {
        assert_eq!(cell(column, &unread), "-", "{column} not read");
    }
    assert_eq!(STATES.style("Enabled").fg, Some(Color::Green));
    assert_eq!(STATES.style("Deploying").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Disabled").fg, Some(Color::Yellow));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "deploying".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(ids(&app), ["E2WEB"]);
    app.cloudfront_state.list.rows.filter = "webacl".into();
    assert_eq!(ids(&app), ["E2WEB"], "hidden columns match too");
    app.cloudfront_state.list.rows.filter = "status:disabled".into();
    assert_eq!(ids(&app), ["E1STG"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.cloudfront_state.list.rows.items.is_empty());
    assert!(matches!(
        app.cloudfront_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.cloudfront_state;
    state
        .drive(&scope, "CloudFront distributions read", async {
            Err(anyhow::anyhow!(
                "AccessDenied: cloudfront:ListDistributions"
            ))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(
            &scope,
            "CloudFront distributions read",
            std::future::pending(),
        )
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("cloudfront:ListDistributions") && !text.contains("E2WEB"),
        "{text}"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.cloudfront_state.load_status(), ReadStatus::Failed);
    assert!(app
        .cloudfront_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn right_expands_a_row_and_enter_opens_its_page() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.cloudfront_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Staging: Yes"));
    assert!(app.cloudfront_state.view.is_none());
    press(&mut app, KeyCode::Enter);
    let view = app.cloudfront_state.view.as_ref().expect("Enter opens it");
    assert_eq!(view.source.id, "E1STG");
    assert_eq!(app.breadcrumbs(), "CloudFront > Distributions > E1STG");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list_and_name_no_region() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://console.aws.amazon.com/cloudfront/v4/home#/distributions"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:cloudfront::123456789012:distribution/E1STG")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws cloudfront list-distributions "),
        "{line}"
    );
    assert!(!line.contains("--region"), "global: {line}");
    assert!(!line.contains("E2WEB"), "never the highlighted row: {line}");
}

/// The page read of `E2WEB`: two origins, a behavior before the default
/// one, a 404 page and tags.
fn detail() -> DistributionDetail {
    let web = app().cloudfront_state.list.rows.items[0].clone();
    DistributionDetail {
        distribution: Distribution {
            status: "Deployed".into(),
            last_modified: "2026-12-02 11:30:00 (UTC)".into(),
            ..web
        },
        default_root_object: "index.html".into(),
        security_policy: "TLSv1.2_2021".into(),
        logging: "logs.s3.amazonaws.com/web/".into(),
        origins: vec![
            Origin {
                name: "site".into(),
                domain_name: "site.s3.us-east-1.amazonaws.com".into(),
                kind: "S3".into(),
                access_control: "E2OAC".into(),
                ..Default::default()
            },
            Origin {
                name: "api".into(),
                domain_name: "api.example.com".into(),
                path: "/v1".into(),
                kind: "Custom".into(),
                shield_region: "us-east-2".into(),
                protocol: "https-only".into(),
                ..Default::default()
            },
        ],
        behaviors: (0..11)
            .map(|precedence| Behavior {
                precedence,
                path_pattern: if precedence == 10 {
                    String::new()
                } else {
                    format!("/p{precedence}/*")
                },
                origin: "site".into(),
                viewer_protocol: "redirect-to-https".into(),
                cache_policy: "658327ea".into(),
                ..Default::default()
            })
            .collect(),
        error_pages: vec![ErrorPage {
            error_code: 404,
            response_page_path: "/404.html".into(),
            response_code: "404".into(),
            min_ttl: Some(10),
        }],
        tags: Some(Ok(vec![("team".into(), "web".into())])),
        invalidations: Some(Ok(vec![Invalidation {
            id: "I2J0".into(),
            status: "InProgress".into(),
            created: "2026-12-03 10:00:00 (UTC)".into(),
        }])),
        origin_groups: vec![OriginGroup {
            name: "failover".into(),
            members: vec!["site".into(), "api".into()],
            failover_codes: vec![500, 503],
            selection_criteria: "default".into(),
        }],
        geo_restriction: "whitelist".into(),
        geo_countries: vec!["US".into(), "CA".into()],
        ssl_support_method: "sni-only".into(),
        ..Default::default()
    }
}

/// The page of `E2WEB`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<DistributionDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "cloudfront:distribution:E2WEB");
    let view = app
        .cloudfront_state
        .view
        .as_mut()
        .expect("Enter opens the page");
    let (started, _) = view
        .read
        .drive(
            &scope,
            "CloudFront distribution read failed",
            || async move { result.map(Box::new) },
        )
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn a_page_shows_only_the_id_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert!(matches!(
        app.cloudfront_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("ID: E1STG"), "{text}");
    assert!(
        text.contains("Distribution domain name: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn the_details_show_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let source = &app.cloudfront_state.view.as_ref().unwrap().source;
    let ready = ReadStatus::Ready { at: None };
    let names: Vec<&str> = fields(source, Some(&detail()), ready)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "ID",
            "Distribution domain name",
            "ARN",
            "Status",
            "Last modified",
            "Description",
            "Price class",
            "HTTP version",
            "Alternate domain names",
            "Custom SSL certificate",
            "Security policy",
            "SSL support method",
            "Standard logging",
            "Include cookies (logging)",
            "IPv6",
            "Default root object",
            "Web ACL",
            "Staging",
            "Continuous deployment policy ID",
            "Geographic restrictions",
            "Anycast IP list",
            "Connection mode",
            "In-progress invalidations",
            "Trusted key groups",
            "Trusted signers",
        ]
    );
    let text = screen(&app);
    for field in [
        "Status: Enabled",
        "Last modified: 2026-12-02 11:30:00 (UTC)",
        "Price class: Use only North America and Europe",
        "HTTP version: HTTP/2 and HTTP/3",
        "Alternate domain names: www.example.com, example.com",
        "Security policy: TLSv1.2_2021",
        "Standard logging: logs.s3.amazonaws.com/web/",
        "Default root object: index.html",
        "Staging: No",
        "SSL support method: sni-only",
        "Geographic restrictions: Allow list: US, CA",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    let off = DistributionDetail {
        logging: String::new(),
        ..detail()
    };
    let logging = fields(source, Some(&off), ready)
        .into_iter()
        .find(|(name, _)| *name == "Standard logging")
        .unwrap()
        .1;
    assert_eq!(logging, "Off");
}

#[tokio::test]
async fn each_tab_shows_its_table() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(text.contains("Origins (2)"), "{text}");
    for cell in ["E2OAC", "/v1", "Custom", "us-east-2", "HTTPS only"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Origin groups (1)")
            && text.contains("failover")
            && text.contains("site, api")
            && text.contains("500, 503"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Behaviors (11)"), "{text}");
    assert!(text.contains("Redirect HTTP to HTTPS"));
    let view = app.cloudfront_state.view.as_ref().unwrap();
    let order: Vec<usize> = view
        .behaviors
        .filtered()
        .iter()
        .map(|b| b.precedence)
        .collect();
    assert_eq!(order, (0..11).collect::<Vec<_>>(), "10 after 9");
    let default = view
        .behaviors
        .filtered()
        .last()
        .map(|b| (*b).clone())
        .unwrap();
    let (_, read) = BEHAVIOR_COLUMNS
        .iter()
        .find(|(id, _)| *id == "Path pattern")
        .unwrap();
    assert_eq!(read(&default), "Default (*)");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Error pages (1)") && text.contains("/404.html"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Invalidations (1)") && text.contains("I2J0") && text.contains("In progress"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn failed_tags_leave_the_rest_of_the_page() {
    let mut app = entered(Ok(DistributionDetail {
        tags: Some(Err("CloudFront ListTagsForResource: AccessDenied".into())),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Origins (2)"));
    app.cloudfront_state.view.as_mut().unwrap().tab = super::Tab::Tags;
    let text = screen(&app);
    assert!(text.contains("ListTagsForResource"), "{text}");
    assert!(
        text.contains("Default root object: index.html"),
        "the details stay"
    );
}

#[tokio::test]
async fn failed_policy_names_show_a_line_under_the_table() {
    let app = entered(Ok(DistributionDetail {
        policy_names_error: Some("CloudFront ListCachePolicies: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("Origins (2)"), "the table stays: {text}");
    assert!(
        text.contains("Policy names unavailable: CloudFront ListCachePolicies"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDenied: cloudfront:GetDistribution".into())).await;
    let text = screen(&app);
    assert!(text.contains("cloudfront:GetDistribution"), "{text}");
    assert!(text.contains("Default root object: unavailable"), "{text}");
    assert!(!text.contains("E2OAC"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    press_ctrl(&mut app, 'r');
    let view = app.cloudfront_state.view.as_ref().unwrap();
    assert!(view.origins.rows.items.is_empty(), "nothing older shows");
    assert!(matches!(
        app.cloudfront_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc);
    assert!(
        app.cloudfront_state.view.is_some(),
        "Esc cancels the read first"
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.cloudfront_state.view.is_none());
    assert_eq!(ids(&app), ["E1STG", "E2WEB"]);
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_distribution_and_name_no_region() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://console.aws.amazon.com/cloudfront/v4/home#/distributions/E2WEB"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:cloudfront::123456789012:distribution/E2WEB")
    );
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let origins = line(&app);
    assert!(
        origins.starts_with("aws cloudfront get-distribution ") && origins.contains("E2WEB"),
        "{origins}"
    );
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
        assert!(line(&app).starts_with("aws cloudfront get-distribution "));
    }
    press(&mut app, KeyCode::Tab);
    let invalidations = line(&app);
    assert!(
        invalidations.starts_with("aws cloudfront list-invalidations ")
            && invalidations.contains("E2WEB"),
        "{invalidations}"
    );
    press(&mut app, KeyCode::Tab);
    let tags = line(&app);
    assert!(
        tags.starts_with("aws cloudfront list-tags-for-resource ")
            && tags.contains("arn:aws:cloudfront::123456789012:distribution/E2WEB"),
        "{tags}"
    );
    for text in [origins, tags] {
        assert!(!text.contains("--region"), "global: {text}");
    }
}

#[tokio::test]
async fn distributions_are_bookmarkable_targets_of_event_history_and_config() {
    let list = app();
    let page = entered(Ok(detail())).await;
    for (app, id, name) in [
        (&list, "E1STG", "e1stg.cloudfront.net"),
        (&*page, "E2WEB", "e2web.cloudfront.net"),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::Distribution, id, name, "global"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (label, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(label, format!("Distribution {id} ({name})"));
        assert_eq!(
            names,
            [
                id.to_string(),
                format!("arn:aws:cloudfront::123456789012:distribution/{id}")
            ]
        );
        assert_eq!(region, "us-east-1", "CloudFront records its events there");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_distribution_arn_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:cloudfront::123456789012:distribution/E2WEB";
    let target = Resource::from_arn(arn).unwrap();
    let mut app = App::new_without_client("beta".into(), Some("eu-west-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::CloudFrontDistributions);
    assert_eq!(app.aws.config.region, "eu-west-1", "any Region lists it");
    assert_eq!(app.cloudfront_state.pending.as_deref(), Some("E2WEB"));
    let scope = scope(&app);
    let state = &mut app.cloudfront_state;
    state
        .drive(&scope, "CloudFront distributions read", async {
            Ok(vec![distribution("E1STG"), distribution("E2WEB")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(
            &scope,
            "CloudFront distributions read",
            std::future::pending(),
        )
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.cloudfront_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "E2WEB");
    assert_eq!(
        app.cloudfront_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_distribution_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "E1STG"), (page, "E2WEB")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, id, "the entered page, else the selected row");
        assert!(crate::finder::State::related_available(&app));
        assert!(
            screen(&app).contains("^l related"),
            "the status bar says so"
        );
        press_ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

#[tokio::test]
async fn enter_on_an_s3_origin_opens_its_bucket_and_another_expands() {
    let mut app = entered(Ok(detail())).await;
    let view = app.cloudfront_state.view.as_ref().unwrap();
    let names: Vec<&str> = view
        .origins
        .filtered()
        .iter()
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(names, ["api", "site"], "by name");
    let (_, opens_in) = ORIGIN_COLUMNS
        .iter()
        .find(|(id, _)| *id == "Opens in")
        .unwrap();
    let cells: Vec<String> = view
        .origins
        .filtered()
        .iter()
        .map(|o| opens_in(o))
        .collect();
    assert_eq!(cells, ["", "S3 › Buckets"]);
    assert!(crate::finder::navigation::opens(&app, Some(Action::Select)));

    press(&mut app, KeyCode::Enter);
    assert!(
        app.resource_finder.pending_open.is_none(),
        "a custom origin"
    );
    let view = app.cloudfront_state.view.as_ref().unwrap();
    assert_eq!(
        view.origins.rows.expanded_item,
        Some(0),
        "it expands instead"
    );

    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let bucket = app.resource_finder.pending_open.take().unwrap();
    let found = (bucket.kind, bucket.id.as_str(), bucket.arn.as_str());
    assert_eq!(found, (ResourceKind::Bucket, "site", "arn:aws:s3:::site"));

    press(&mut app, KeyCode::Tab);
    let behaviors = crate::finder::navigation::opens(&app, Some(Action::Select));
    assert!(!behaviors, "Behaviors keep Enter for their rows");
}

#[test]
fn origin_and_behavior_columns_show_what_was_read_and_a_dash_for_the_rest() {
    let origin = Origin {
        http_port: Some(80),
        ssl_protocols: vec!["TLSv1.2".into()],
        connection_attempts: Some(3),
        ..Default::default()
    };
    let read = |name: &str| {
        let (_, read) = ORIGIN_COLUMNS.iter().find(|(id, _)| *id == name).unwrap();
        read(&origin)
    };
    assert_eq!(read("HTTP port"), "80");
    assert_eq!(read("Origin SSL protocols"), "TLSv1.2");
    assert_eq!(read("Connection attempts"), "3");
    assert_eq!(
        read("HTTPS port"),
        "",
        "not returned reads empty, shown as -"
    );

    let behavior = Behavior {
        compress: Some(true),
        allowed_methods: vec!["GET".into(), "HEAD".into()],
        function_associations: vec!["viewer-request: arn:f".into()],
        ..Default::default()
    };
    let read = |name: &str| {
        let (_, read) = BEHAVIOR_COLUMNS.iter().find(|(id, _)| *id == name).unwrap();
        read(&behavior)
    };
    assert_eq!(read("Compress objects automatically"), "Yes");
    assert_eq!(read("Allowed HTTP methods"), "GET, HEAD");
    assert_eq!(read("Function associations"), "viewer-request: arn:f");
    assert_eq!(read("Smooth streaming"), "");
}
