//! Every box frames its title the same way: `╭─ Title ───╮`, never
//! `╭Title ───╮`. The shared renderers frame whatever title they are given,
//! so these tests render the screens rather than trust each caller.
use crate::app::{App, Service};
use crate::keymap::{Action, Mode};
use ratatui::{backend::TestBackend, Terminal};

/// Each screen line, for a 200 by 50 terminal.
fn lines(app: &App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// The top-left corners followed by anything but a border line.
fn bare_titles(app: &App) -> Vec<String> {
    lines(app)
        .into_iter()
        .filter_map(|line| {
            let at = line.find('╭')?;
            let after: String = line[at..].chars().skip(1).take(24).collect();
            (!after.starts_with('─')).then(|| format!("╭{after}"))
        })
        .collect()
}

fn opened(service: Service) -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

#[test]
fn format_title_frames_once() {
    assert_eq!(super::format_title("APIs (0) "), "─ APIs (0) ─");
    assert_eq!(super::format_title(" ─ Tags (2) ─ "), "─ Tags (2) ─");
    assert_eq!(
        super::format_title(&super::format_title("Help")),
        "─ Help ─"
    );
}

#[test]
fn every_service_list_frames_its_titles_with_and_without_rows() {
    let mut failures = Vec::new();
    for (service, seed, _) in crate::inventory::pagination_tests::cases() {
        let mut app = opened(service);
        for bare in bare_titles(&app) {
            failures.push(format!("{} (empty): {bare}", service.name()));
        }
        seed(&mut app);
        for bare in bare_titles(&app) {
            failures.push(format!("{} (rows): {bare}", service.name()));
        }
        // Read, but none matches: the `(0)` table, as in `╭─ APIs (0) ─`.
        app.handle_action(Action::StartFilter);
        for c in "zz-no-match".chars() {
            app.handle_action(Action::FilterInput(c));
        }
        for bare in bare_titles(&app) {
            failures.push(format!("{} (none match): {bare}", service.name()));
        }
    }
    let insights = opened(Service::CloudWatchInsights);
    for bare in bare_titles(&insights) {
        failures.push(format!("CloudWatch › Logs Insights: {bare}"));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn the_shared_tree_table_frames_a_raw_title() {
    use ratatui::layout::Constraint;
    use ratatui::widgets::Row;
    let mut terminal = Terminal::new(TestBackend::new(60, 5)).unwrap();
    terminal
        .draw(|f| {
            crate::ui::table::render_tree_table(
                f,
                f.area(),
                "orders - Routes ".into(),
                vec!["Route"],
                vec![Row::new(vec!["/orders"])],
                vec![Constraint::Length(20)],
                true,
            )
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let top: String = (0..buffer.area.width)
        .map(|x| buffer[(x, 0)].symbol())
        .collect();
    assert!(top.starts_with("╭─ orders - Routes ─"), "{top}");
}

#[test]
fn an_entered_api_and_the_help_popup_frame_their_titles() {
    use crate::apig::api::RestApi;
    let mut failures = Vec::new();
    for protocol in ["HTTP", "REST"] {
        let mut app = opened(Service::ApiGatewayApis);
        app.apig_state.current_api = Some(RestApi {
            id: "a1".into(),
            name: "orders".into(),
            protocol_type: protocol.into(),
            ..Default::default()
        });
        app.apig_state.routes.items = vec![crate::apig::route::Route {
            route_id: "r1".into(),
            route_key: "/orders".into(),
            target: String::new(),
            authorization_type: "NONE".into(),
            api_key_required: false,
            display_name: "/orders".into(),
            arn: String::new(),
            ..Default::default()
        }]
        .into();
        app.apig_state.resources.items = vec![crate::apig::resource::Resource {
            id: "root".into(),
            path: "/".into(),
            parent_id: None,
            methods: vec!["GET".into()],
            display_name: "/".into(),
            arn: String::new(),
        }]
        .into();
        for bare in bare_titles(&app) {
            failures.push(format!("{protocol} API: {bare}"));
        }
    }
    let mut app = opened(Service::ApiGatewayApis);
    app.handle_action(Action::ShowHelp);
    assert_eq!(app.mode, Mode::HelpModal);
    for bare in bare_titles(&app) {
        failures.push(format!("Help: {bare}"));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
