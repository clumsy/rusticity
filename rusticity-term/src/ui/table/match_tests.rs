//! The text a filter matched is marked in the cells that show it: every
//! occurrence, in any case, in every table and popup list with a text
//! filter, and on the selected row too. No AWS request.
use super::{Matches, MARKED};
use crate::app::{App, Service};
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    backend::TestBackend,
    buffer::Buffer,
    style::{Color, Modifier, Style},
    text::Span,
    Terminal,
};
use rusticity_core::ecs::EcsCluster;

const WIDTH: u16 = 160;
const HEIGHT: u16 = 30;

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

/// `text` typed into the filter of the list on screen, through the keys.
fn type_filter(app: &mut App, text: &str) {
    app.handle_action(Action::StartFilter);
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn draw(app: &App) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

fn is_mark(buffer: &Buffer, x: u16, y: u16) -> bool {
    let cell = &buffer[(x, y)];
    cell.modifier.contains(Modifier::REVERSED) && cell.fg == Color::Yellow
}

/// Each run of marked cells on screen, as (line, text), in reading order.
fn marks(buffer: &Buffer) -> Vec<(u16, String)> {
    let mut found = Vec::new();
    for y in 0..buffer.area.height {
        let mut run = String::new();
        for x in 0..buffer.area.width {
            if is_mark(buffer, x, y) {
                run.push_str(buffer[(x, y)].symbol());
            } else if !run.is_empty() {
                found.push((y, std::mem::take(&mut run)));
            }
        }
        if !run.is_empty() {
            found.push((y, run));
        }
    }
    found
}

fn line(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

fn texts(spans: &[Span]) -> Vec<String> {
    spans.iter().map(|s| s.content.to_string()).collect()
}

#[test]
fn a_text_filter_marks_every_occurrence_in_any_case() {
    let green = Style::default().fg(Color::Green);
    let spans = Matches::text("web").spans("Web-api of web", green);
    assert_eq!(texts(&spans), ["Web", "-api of ", "web"]);
    let marked = green.patch(crate::ui::styles::filter_match());
    assert_eq!(
        spans.iter().map(|s| s.style).collect::<Vec<_>>(),
        [marked, green, marked]
    );
    // The whole filter, spaces included, as table filters match it.
    let spans = Matches::text("of web").spans("Web-api of web", green);
    assert_eq!(texts(&spans), ["Web-api ", "of web"]);
    assert_eq!(
        texts(&Matches::text("xyz").spans("Web", green)),
        ["Web"],
        "no match, no mark"
    );
}

#[test]
fn words_mark_each_word_and_overlaps_merge() {
    let spans = Matches::words("east US").spans("us-east-1", Style::default());
    assert_eq!(texts(&spans), ["us", "-", "east", "-1"]);
    let spans = Matches::words("ab bc").spans("xabcx", Style::default());
    assert_eq!(texts(&spans), ["x", "abc", "x"], "one mark for both");
}

#[test]
fn nothing_marks_without_a_filter() {
    let style = Style::default().fg(Color::Red);
    for matches in [
        Matches::none(),
        Matches::text(""),
        Matches::text("  "),
        Matches::words(" \t "),
    ] {
        assert!(matches.is_empty());
        assert_eq!(matches.spans("a b", style), [Span::styled("a b", style)]);
    }
}

#[test]
fn marks_keep_whole_characters() {
    let spans = Matches::text("ü").spans("Grüße ÜBER", Style::default());
    assert_eq!(texts(&spans), ["Gr", "ü", "ße ", "Ü", "BER"]);
    let spans = Matches::text("bucket").spans("🪣 my-bucket", Style::default());
    assert_eq!(texts(&spans), ["🪣 my-", "bucket"]);
}

fn cluster(name: &str) -> EcsCluster {
    EcsCluster {
        name: name.into(),
        // No ARN: the ARN column holds `cluster` too and the filter reads it.
        status: "ACTIVE".into(),
        active_services: 1,
        ..Default::default()
    }
}

fn ecs() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::EcsClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ecs_state.list.rows.items = vec![
        cluster("cluster-web"),
        cluster("web-cluster-2"),
        cluster("batch"),
    ]
    .into();
    crate::ecs::mark_loaded(&mut app);
    app
}

#[test]
fn a_list_marks_its_filter_in_each_row_the_selected_one_too() {
    let mut app = ecs();
    type_filter(&mut app, "CLU");
    press(&mut app, KeyCode::Esc);
    let buffer = draw(&app);
    let found = marks(&buffer);
    let words: Vec<&str> = found.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(words, ["clu", "clu"], "{found:?}");
    // The header holds `Cluster` but is never marked.
    let header = found
        .iter()
        .all(|(y, _)| !line(&buffer, *y).contains("Cluster ↑"));
    assert!(header, "{found:?}");
    // The selected row shows its mark on the highlight.
    let (selected, _) = found[0];
    let row = line(&buffer, selected);
    assert!(row.contains("► cluster-web"), "{row}");
    let first = (0..WIDTH).find(|&x| is_mark(&buffer, x, selected)).unwrap();
    assert_eq!(
        buffer[(first, selected)].bg,
        Color::DarkGray,
        "the highlight sets the background; the mark stays reversed"
    );
}

#[test]
fn an_expanded_row_marks_values_never_field_names() {
    let mut app = ecs();
    type_filter(&mut app, "clu");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Right);
    let buffer = draw(&app);
    let detail = (0..HEIGHT)
        .find(|&y| line(&buffer, y).contains("Cluster: cluster-web"))
        .expect("the expanded row");
    let found: Vec<String> = marks(&buffer)
        .into_iter()
        .filter(|(y, _)| *y == detail)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(found, ["clu"], "only the value: {}", line(&buffer, detail));
    let name_at = line(&buffer, detail).find("Cluster:").unwrap();
    let x = line(&buffer, detail)[..name_at].chars().count() as u16;
    assert!(!is_mark(&buffer, x, detail), "the field name is not marked");
}

#[test]
fn clearing_the_filter_clears_the_marks() {
    let mut app = ecs();
    type_filter(&mut app, "web");
    assert!(!marks(&draw(&app)).is_empty());
    for _ in 0..3 {
        press(&mut app, KeyCode::Backspace);
    }
    assert!(marks(&draw(&app)).is_empty());
}

/// The lists whose filter is a query their cells need not hold.
const QUERIES: &[Service] = &[Service::ResourceExplorerResources];

#[test]
fn every_list_marks_the_filter_it_was_typed() {
    let mut failures = Vec::new();
    for (service, seed, _) in crate::inventory::pagination_tests::cases() {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.current_service = service;
        app.service_selected = true;
        app.mode = Mode::Normal;
        seed(&mut app);
        type_filter(&mut app, "web");
        MARKED.with(|marked| marked.borrow_mut().clear());
        draw(&app);
        let drawn = MARKED.with(|marked| marked.borrow().clone());
        let expected = if QUERIES.contains(&service) {
            Matches::none()
        } else {
            Matches::text("web")
        };
        // S3 buckets draw their own tree; see the test below.
        if service == Service::S3Buckets {
            continue;
        }
        if !drawn.contains(&expected) {
            failures.push(format!("{}: marked {drawn:?}", service.name()));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn s3_buckets_and_objects_mark_their_filters() {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::S3Buckets;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.s3_state.buckets.items = ["app-logs", "LOGS-archive", "site"]
        .into_iter()
        .map(|name| crate::s3::Bucket {
            name: name.into(),
            region: "us-east-1".into(),
            creation_date: String::new(),
        })
        .collect::<Vec<_>>()
        .into();
    crate::s3::inventory::mark_loaded(&mut app);
    app.s3_state.buckets.filter = "logs".into();
    let found: Vec<String> = marks(&draw(&app)).into_iter().map(|(_, t)| t).collect();
    assert_eq!(found, ["logs", "LOGS"]);

    app.s3_state.current_bucket = Some("app-logs".into());
    app.s3_state.objects = ["notes.txt", "keynote.md", "image.png"]
        .into_iter()
        .map(|key| crate::s3::Object {
            key: key.into(),
            size: 1,
            last_modified: String::new(),
            is_prefix: false,
            storage_class: "STANDARD".into(),
        })
        .collect();
    app.s3_state.object_filter = "note".into();
    let found: Vec<String> = marks(&draw(&app)).into_iter().map(|(_, t)| t).collect();
    assert_eq!(found, ["note", "note"]);
}

#[test]
fn api_gateway_trees_mark_their_filter() {
    use crate::apig::{api::RestApi, resource::Resource};
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::ApiGatewayApis;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.apig_state.current_api = Some(RestApi {
        id: "api123".into(),
        name: "api".into(),
        protocol_type: "REST".into(),
        description: String::new(),
        created_date: String::new(),
        api_key_source: String::new(),
        endpoint_configuration: String::new(),
        disable_execute_api_endpoint: false,
        status: String::new(),
        security_policy: String::new(),
        ..Default::default()
    });
    let scope = crate::async_read::ReadScope::from_app(&app, "test");
    app.apig_state.tree_read = Some(crate::elb::DetailRead::ready(
        scope,
        crate::apig::detail::Tree::Resources(Vec::new(), Default::default()).into(),
    ));
    app.apig_state.resources.items = ["/orders", "/users"]
        .into_iter()
        .map(|path| Resource {
            id: path.into(),
            path: path.into(),
            display_name: path.into(),
            parent_id: None,
            methods: Vec::new(),
            arn: String::new(),
        })
        .collect::<Vec<_>>()
        .into();
    app.apig_state.route_filter = "ORD".into();
    let buffer = draw(&app);
    let found = marks(&buffer);
    // Each cell of the kept row that shows it.
    assert!(!found.is_empty());
    for (y, text) in &found {
        assert_eq!(text, "ord");
        assert!(line(&buffer, *y).contains("/orders"), "{found:?}");
    }
}

#[test]
fn every_popup_list_marks_each_word_of_its_filter() {
    let picker = |mode: Mode| {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.mode = mode;
        app
    };
    let mut services = picker(Mode::ServicePicker);
    services.service_picker.filter = "ec2 inst".into();
    let found: Vec<String> = marks(&draw(&services))
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(found, ["EC2", "Inst"], "EC2 › Instances");

    let mut regions = picker(Mode::RegionPicker);
    regions.region_filter = "east us".into();
    let found = marks(&draw(&regions));
    assert!(!found.is_empty());
    for (y, _) in &found {
        assert!(line(&draw(&regions), *y).contains("us-east"), "{found:?}");
    }

    let mut tabs = picker(Mode::TabPicker);
    for name in ["S3 › Buckets", "IAM › Roles"] {
        tabs.tabs.push(crate::app::Tab {
            id: crate::tab_runtime::TabId::new(),
            service: Service::S3Buckets,
            title: name.into(),
            breadcrumb: name.into(),
        });
    }
    tabs.tab_filter = "roles".into();
    let found: Vec<String> = marks(&draw(&tabs)).into_iter().map(|(_, t)| t).collect();
    assert_eq!(found, ["Roles"]);

    let mut insights = App::new_without_client("test".into(), Some("us-east-1".into()));
    insights.current_service = Service::CloudWatchInsights;
    insights.service_selected = true;
    insights.mode = Mode::InsightsInput;
    insights.insights_state.insights.insights_focus = crate::app::InsightsFocus::LogGroupSearch;
    insights.insights_state.insights.show_dropdown = true;
    insights.insights_state.insights.log_group_search = "lambda".into();
    insights.insights_state.insights.log_group_matches =
        vec!["/aws/lambda/web".into(), "/aws/Lambda/batch".into()];
    let found: Vec<String> = marks(&draw(&insights))
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(found, ["lambda", "Lambda"]);
}

#[test]
fn table_pickers_mark_each_word_of_their_filter() {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.profile_filter = "dev  admin".into();
    app.mode = Mode::ProfilePicker;
    MARKED.with(|marked| marked.borrow_mut().clear());
    draw(&app);
    let drawn = MARKED.with(|marked| marked.borrow().clone());
    assert!(drawn.contains(&Matches::words("dev admin")), "{drawn:?}");

    app.session_filter = "prod".into();
    app.mode = Mode::SessionPicker;
    MARKED.with(|marked| marked.borrow_mut().clear());
    draw(&app);
    let drawn = MARKED.with(|marked| marked.borrow().clone());
    assert!(drawn.contains(&Matches::words("prod")), "{drawn:?}");

    // Bookmarks keep rows holding the whole filter text.
    app.bookmarks.filter = "my table".into();
    app.mode = Mode::BookmarkPicker;
    MARKED.with(|marked| marked.borrow_mut().clear());
    draw(&app);
    let drawn = MARKED.with(|marked| marked.borrow().clone());
    assert!(drawn.contains(&Matches::text("my table")), "{drawn:?}");

    // The finder marks the words it searched, without its qualifiers.
    app.mode = Mode::ResourceFinder;
    for c in "@s3 logs region:us-east-1 app".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(app.resource_finder.input, "@s3 logs region:us-east-1 app");
    MARKED.with(|marked| marked.borrow_mut().clear());
    draw(&app);
    let drawn = MARKED.with(|marked| marked.borrow().clone());
    assert!(drawn.contains(&Matches::words("logs app")), "{drawn:?}");
}

fn log_events(messages: &[String]) -> App {
    use chrono::TimeZone;
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::CloudWatchLogGroups;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.view_mode = crate::app::ViewMode::Events;
    app.log_groups_state.log_events = messages
        .iter()
        .enumerate()
        .map(|(i, message)| rusticity_core::LogEvent {
            timestamp: chrono::Utc
                .timestamp_opt(1_767_225_600 + i as i64, 0)
                .unwrap(),
            message: message.clone(),
            ingestion_time: None,
        })
        .collect();
    app
}

#[test]
fn log_events_mark_their_filter_in_the_case_typed() {
    let mut app = log_events(&[
        "ERROR boom".into(),
        "error minor".into(),
        "an ERROR, then an error".into(),
    ]);
    app.log_groups_state.event_filter = "ERROR".into();
    let found: Vec<String> = marks(&draw(&app)).into_iter().map(|(_, t)| t).collect();
    // As the filter matched: the lowercase event is gone, its word unmarked.
    assert_eq!(found, ["ERROR", "ERROR"]);
    // Expanded, the message value is marked, the field name never.
    app.log_groups_state.expanded_event = Some(0);
    let buffer = draw(&app);
    let detail = (0..HEIGHT)
        .find(|&y| line(&buffer, y).contains("Message: ERROR boom"))
        .expect("the expanded event");
    let on_detail: Vec<String> = marks(&buffer)
        .into_iter()
        .filter(|(y, _)| *y == detail)
        .map(|(_, t)| t)
        .collect();
    assert_eq!(on_detail, ["ERROR"]);
}

/// Long messages of characters wider than a byte are cut and wrapped at a
/// character: cutting at a byte panicked inside one.
#[test]
fn log_events_cut_and_wrap_long_messages_at_characters() {
    let message = "é".repeat(500) + " 🪣 " + &"ü".repeat(300);
    let mut app = log_events(&[message.clone(), "next".into()]);
    let buffer = draw(&app);
    assert!(
        (0..HEIGHT).any(|y| line(&buffer, y).contains("éé…")),
        "the first line, cut"
    );
    app.log_groups_state.expanded_event = Some(0);
    let buffer = draw(&app);
    let shown: String = (0..HEIGHT).map(|y| line(&buffer, y)).collect();
    assert!(
        shown.contains("Message: éé") && shown.contains("üü"),
        "{shown}"
    );
    app.log_groups_state.event_filter = "é 🪣 ü".into();
    let found: Vec<String> = marks(&draw(&app)).into_iter().map(|(_, t)| t).collect();
    assert!(!found.is_empty(), "the wrapped value is marked");
}
