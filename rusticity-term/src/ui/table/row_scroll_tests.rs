//! A table taller than the screen scrolls only when the selection leaves
//! the rows on screen: moving back up from the bottom moves the selection
//! among the rows shown, with or without an expanded row. No AWS request.
use crate::app::{App, Service};
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const WIDTH: u16 = 160;
/// Short, so a few keys reach the bottom and the top of the rows on screen.
const HEIGHT: u16 = 20;

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

/// A frame, as the app draws one after each key.
fn draw(app: &App, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, height)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

/// The screen line of the selected row: the one highlighted across a
/// table, inside its border.
fn cursor(app: &App, height: u16) -> Option<usize> {
    let buffer = draw(app, height);
    let highlight = crate::ui::styles::highlight().bg;
    (0..height).find_map(|y| {
        let lit = (0..WIDTH)
            .filter(|&x| Some(buffer[(x, y)].bg) == highlight)
            .count();
        (buffer[(0, y)].symbol() == "│" && lit > usize::from(WIDTH) / 2).then_some(usize::from(y))
    })
}

/// `keys` with no frame between them: the next frame shows the selection on
/// the bottom line, as it would after a frame per key.
fn walk(app: &mut App, code: KeyCode, keys: usize) {
    for _ in 0..keys {
        press(app, code);
    }
}

/// The rows seeded in each list count as a fresh read, for the lists that
/// show rows only after one.
fn loaded(app: &mut App) {
    use crate::async_read::ReadScope;
    let scope = ReadScope::from_app(app, "test");
    app.acm_state.inventory.mark_loaded(scope.clone());
    app.ec2_state.inventory.mark_loaded(scope.clone());
    app.load_balancers_state
        .inventory
        .mark_loaded(scope.clone());
    app.target_groups_state.inventory.mark_loaded(scope.clone());
    app.resource_explorer_state.read =
        Some(crate::elb::DetailRead::ready(scope, Default::default()));
    crate::eventbridge::mark_loaded(app);
    crate::rds::inventory::mark_loaded(app);
    crate::secretsmanager::inventory::mark_loaded(app);
    crate::bedrock::mark_loaded(app);
    crate::ecs::mark_loaded(app);
    crate::eks::mark_loaded(app);
    crate::route53::mark_loaded(app);
    crate::vpc::inventory::mark_loaded(app);
    crate::vpc::subnets::mark_loaded(app);
    crate::vpc::route_tables::mark_loaded(app);
    crate::vpc::internet_gateways::mark_loaded(app);
    crate::vpc::nat_gateways::mark_loaded(app);
    crate::vpc::network_acls::mark_loaded(app);
    crate::vpc::endpoints::mark_loaded(app);
    crate::vpc::transit_gateways::mark_loaded(app);
    crate::ssm::mark_loaded(app);
    crate::cloudfront::mark_loaded(app);
    crate::codeconnections::mark_loaded(app);
    crate::codeartifact::mark_loaded(app);
    crate::codedeploy::mark_loaded(app);
    crate::codecommit::mark_loaded(app);
    crate::msk::mark_loaded(app);
    crate::emr::mark_loaded(app);
    crate::mq::mark_loaded(app);
    crate::apprunner::mark_loaded(app);
    crate::appsync::mark_loaded(app);
    crate::batch::mark_loaded(app);
    crate::iam::policies::mark_loaded(app);
    crate::lambda::layers::mark_loaded(app);
    crate::ecs::task_definitions::mark_loaded(app);
    crate::guardduty::mark_loaded(app);
    crate::securityhub::mark_loaded(app);
    crate::ssm::nodes::mark_loaded(app);
    crate::cw::dashboards::mark_loaded(app);
    crate::cw::metrics::mark_loaded(app);
    crate::organizations::mark_loaded(app);
    crate::hyperpod::mark_loaded(app);
    crate::sagemaker::mark_loaded(app);
    crate::ses::mark_loaded(app);
    crate::redshift::mark_loaded(app);
    crate::glue::mark_loaded(app);
    crate::athena::mark_loaded(app);
    crate::opensearch::mark_loaded(app);
    crate::waf::mark_loaded(app);
    crate::firehose::mark_loaded(app);
    crate::codebuild::mark_loaded(app);
    crate::ebs::mark_loaded(app);
    crate::ami::mark_loaded(app);
    crate::snapshots::mark_loaded(app);
    crate::rds::snapshots::mark_loaded(app);
    crate::codepipeline::mark_loaded(app);
    crate::kinesis::mark_loaded(app);
    crate::cognito::mark_loaded(app);
    crate::elasticache::mark_loaded(app);
    crate::autoscaling::mark_loaded(app);
    crate::vpc::elastic_ips::mark_loaded(app);
    crate::vpc::security_groups::mark_loaded(app);
}

fn app(service: Service) -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

/// Down far past the bottom of the screen, then Up: the cursor moves up a
/// line and the rows stay; at the top line Up moves the rows instead.
fn steps_up_in_place(service: Service, seed: fn(&mut App), expand: bool) -> Result<(), String> {
    let mut app = app(service);
    seed(&mut app);
    loaded(&mut app);
    steps_up(app, expand, HEIGHT)
}

fn steps_up(mut app: App, expand: bool, height: u16) -> Result<(), String> {
    draw(&app, height);
    if expand {
        press(&mut app, KeyCode::Right);
    }
    walk(&mut app, KeyCode::Down, 25);
    let mut line = cursor(&app, height).ok_or("no cursor")?;
    let bottom = line;
    // A line up per key until the top line, where the rows move instead.
    for _ in 0..height {
        press(&mut app, KeyCode::Up);
        let up = cursor(&app, height).ok_or("no cursor")?;
        if up == line && line != bottom {
            return Ok(());
        }
        if up + 1 != line {
            return Err(format!(
                "Up moved the cursor from line {line} to {up}, not one line up"
            ));
        }
        line = up;
    }
    Err(format!(
        "Up never moved the rows; the cursor is on line {line}"
    ))
}

#[test]
fn every_list_moves_the_selection_up_among_the_rows_on_screen() {
    let mut failures = Vec::new();
    for (service, seed, _) in crate::inventory::pagination_tests::cases() {
        for expand in [false, true] {
            if let Err(why) = steps_up_in_place(service, seed, expand) {
                let expanded = if expand { " (a row expanded)" } else { "" };
                failures.push(format!("{}{expanded}: {why}", service.name()));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn log_events_move_the_selection_up_among_the_events_on_screen() {
    use chrono::TimeZone;
    for expand in [false, true] {
        let mut app = app(Service::CloudWatchLogGroups);
        app.view_mode = crate::app::ViewMode::Events;
        app.log_groups_state.log_events = (0..100)
            .map(|i| rusticity_core::LogEvent {
                timestamp: chrono::Utc.timestamp_opt(1_767_225_600 + i, 0).unwrap(),
                message: format!("event {i}"),
                ingestion_time: None,
            })
            .collect();
        steps_up(app, expand, HEIGHT).unwrap_or_else(|why| panic!("expanded {expand}: {why}"));
    }
}

#[test]
fn insights_results_move_the_selection_up_among_the_results_on_screen() {
    for expand in [false, true] {
        let mut app = app(Service::CloudWatchInsights);
        app.view_mode = crate::app::ViewMode::InsightsResults;
        app.insights_state.insights.query_completed = true;
        app.insights_state.insights.query_results = (0..100)
            .map(|i| {
                vec![
                    (
                        "@timestamp".to_string(),
                        "2026-01-01 00:00:00.000".to_string(),
                    ),
                    ("@message".to_string(), format!("result {i}")),
                ]
            })
            .collect();
        // The query editor takes the top of the screen.
        steps_up(app, expand, 40).unwrap_or_else(|why| panic!("expanded {expand}: {why}"));
    }
}

/// The rows a table keeps: from the row it showed last, moved up only so
/// its rows fill it, and only once it has rows.
#[test]
fn a_kept_first_row_fills_the_table_and_holds_between_reads() {
    let area = ratatui::layout::Rect::new(0, 5, 80, 20);
    let scroll = super::RowScroll::default();
    let key = super::RowScroll::key("Rows", area);
    assert_eq!(
        scroll.start(key, 100, 17),
        0,
        "a new table starts at its top"
    );
    scroll.keep(key, 40, 100);
    assert_eq!(scroll.start(key, 100, 17), 40);
    // A filter leaves 45 rows: rows 28..45 fill the table, none hidden
    // below empty lines.
    assert_eq!(scroll.start(key, 45, 17), 28);
    assert_eq!(scroll.start(key, 10, 17), 0);
    // Between reads the table has no rows: it keeps its place.
    scroll.keep(key, 0, 0);
    assert_eq!(scroll.start(key, 100, 17), 40);
    // Another table, or this one elsewhere on screen, has its own rows.
    let moved = super::RowScroll::key("Rows", ratatui::layout::Rect::new(0, 6, 80, 20));
    assert_eq!(scroll.start(moved, 100, 17), 0);
    assert_eq!(
        scroll.start(super::RowScroll::key("Other", area), 100, 17),
        0
    );
}

struct Name;

impl super::Column<String> for Name {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        "Name".into()
    }
    fn width(&self) -> u16 {
        20
    }
    fn render(&self, item: &String) -> (String, ratatui::style::Style) {
        (item.clone(), ratatui::style::Style::default())
    }
}

/// The lines of a 13-line table (ten rows) of `rows` with row 0 expanded
/// into five detail lines, drawn with each of `selections` in turn.
fn expanded_table(scroll: &super::RowScroll, selections: &[usize]) -> Vec<String> {
    let rows: Vec<String> = (0..30).map(|i| format!("row-{i:02}")).collect();
    let columns: Vec<Box<dyn super::Column<String>>> = vec![Box::new(Name)];
    let mut terminal = Terminal::new(TestBackend::new(40, 13)).unwrap();
    for &selected in selections {
        terminal
            .draw(|frame| {
                super::render_table(
                    frame,
                    super::TableConfig {
                        items: rows.iter().collect(),
                        selected_index: selected,
                        expanded_index: Some(0),
                        columns: &columns,
                        sort_column: "",
                        sort_direction: crate::common::SortDirection::Asc,
                        title: "Rows".into(),
                        area: frame.area(),
                        get_expanded_content: Some(Box::new(|_: &String| {
                            (0..5)
                                .map(|i| (format!("f{i}: v{i}"), ratatui::style::Style::default()))
                                .collect()
                        })),
                        is_active: true,
                        column_scroll: None,
                        matches: crate::ui::table::Matches::none(),
                        row_scroll: scroll,
                    },
                )
            })
            .unwrap();
    }
    let buffer = terminal.backend().buffer();
    (0..13)
        .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

#[test]
fn details_of_a_row_scrolled_off_the_top_show_their_lines_still_on_screen() {
    let scroll = super::RowScroll::default();
    // Row 7 is the twelfth line: rows 0 and two of its details scroll off.
    let lines = expanded_table(&scroll, &[0, 7]);
    assert!(lines[2].contains("f2: v2"), "{lines:#?}");
    assert!(lines[4].contains("╰ f4: v4"), "{lines:#?}");
    assert!(lines[5].contains("row-01"), "{lines:#?}");
    // Back up to row 4: it is on screen, so nothing moves.
    let back = expanded_table(&scroll, &[0, 7, 6, 5, 4]);
    assert_eq!(back[2], lines[2], "{back:#?}");
}

/// The screen line of the selected row of a popup list: the line between the
/// header and tab bar and the status bar with the most cells on the
/// highlight background.
fn list_cursor(app: &App, height: u16) -> Option<usize> {
    let buffer = draw(app, height);
    let highlight = crate::ui::styles::highlight().bg;
    (2..height - 1)
        .map(|y| {
            let lit = (0..WIDTH)
                .filter(|&x| Some(buffer[(x, y)].bg) == highlight)
                .count();
            (lit, usize::from(y))
        })
        .filter(|&(lit, _)| lit > 0)
        .max_by_key(|&(lit, y)| (lit, std::cmp::Reverse(y)))
        .map(|(_, y)| y)
}

/// Down far past the bottom of the list, then Up: the cursor moves up a line
/// per key, the rows stay, and only at the top line do the rows move.
fn list_steps_up(mut app: App, height: u16) -> Result<(), String> {
    draw(&app, height);
    walk(&mut app, KeyCode::Down, 25);
    let mut line = list_cursor(&app, height).ok_or("no cursor")?;
    let bottom = line;
    for _ in 0..height {
        press(&mut app, KeyCode::Up);
        let up = list_cursor(&app, height).ok_or("no cursor")?;
        if up == line && line != bottom {
            return Ok(());
        }
        if up + 1 != line {
            return Err(format!(
                "Up moved the cursor from line {line} to {up}, not one line up"
            ));
        }
        line = up;
    }
    Err(format!(
        "Up never moved the rows; the cursor is on line {line}"
    ))
}

#[test]
fn every_popup_list_moves_the_selection_up_among_the_rows_on_screen() {
    let mut failures = Vec::new();
    let mut check = |name: &str, app: App, height: u16| {
        if let Err(why) = list_steps_up(app, height) {
            failures.push(format!("{name}: {why}"));
        }
    };

    let mut services = App::new_without_client("test".into(), Some("us-east-1".into()));
    services.mode = Mode::ServicePicker;
    services.service_picker.filter_active = false;
    check("Service picker", services, HEIGHT);

    let mut regions = App::new_without_client("test".into(), Some("us-east-1".into()));
    regions.mode = Mode::RegionPicker;
    regions.region_filter_active = false;
    check("Region picker", regions, HEIGHT);

    let mut tabs = App::new_without_client("test".into(), Some("us-east-1".into()));
    for i in 0..40 {
        tabs.tabs.push(crate::app::Tab {
            id: crate::tab_runtime::TabId::new(),
            service: Service::S3Buckets,
            title: format!("tab {i}"),
            breadcrumb: format!("S3 › Buckets {i}"),
        });
    }
    tabs.mode = Mode::TabPicker;
    tabs.tab_filter_active = false;
    check("Tab picker", tabs, HEIGHT);

    // EC2 instances have more columns than the popup has lines.
    let mut preferences = app(Service::Ec2Instances);
    preferences.mode = Mode::ColumnSelector;
    check("Preferences", preferences, HEIGHT);

    let mut insights = app(Service::CloudWatchInsights);
    insights.mode = Mode::InsightsInput;
    insights.insights_state.insights.insights_focus = crate::app::InsightsFocus::LogGroupSearch;
    insights.insights_state.insights.show_dropdown = true;
    insights.insights_state.insights.log_group_matches = (0..30)
        .map(|i| format!("/aws/lambda/group-{i:02}"))
        .collect();
    check("Logs Insights log groups", insights, 40);

    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
