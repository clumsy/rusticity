//! Shift+Left/Right scroll the columns of any table wider than the screen:
//! the first column stays, `« ` and ` »` mark hidden columns, and the status
//! bar says so. No AWS request.
use crate::app::{App, Service};
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{InternetGateway, Subnet};

fn shift(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::SHIFT), app.mode).unwrap();
    app.handle_action(action);
}

/// Each screen line at `width` by 30.
fn lines(app: &App, width: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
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

/// The header row of the table on screen.
fn header(app: &App, width: u16, first: &str) -> String {
    lines(app, width)
        .into_iter()
        .find(|l| l.contains(first) && l.contains('⋮'))
        .unwrap_or_default()
}

fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

fn subnets() -> App {
    let mut app = app(Service::VpcSubnets);
    app.subnets_state.list.rows.items = vec![Subnet {
        subnet_id: "subnet-0123456789abcdef0".into(),
        vpc_id: "vpc-0123456789abcdef0".into(),
        ..Default::default()
    }]
    .into();
    // Every column but Name, far wider than the screen.
    app.subnets_state.list.visible = crate::vpc::subnets::COLUMNS
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| *id != "Name")
        .collect();
    crate::vpc::subnets::mark_loaded(&mut app);
    app
}

/// EC2 › Instances with all of its columns, as in the report.
fn instances() -> App {
    let mut app = app(Service::Ec2Instances);
    app.ec2_state.table.items = vec![Default::default(); 3].into();
    app.ec2_visible_column_ids = crate::ec2::Column::ids();
    app
}

#[test]
fn shift_arrows_scroll_columns_and_plain_arrows_still_fold_rows() {
    for (key, scroll, fold) in [
        (
            KeyCode::Right,
            Action::ScrollColumnsRight,
            Action::ExpandRow,
        ),
        (
            KeyCode::Left,
            Action::ScrollColumnsLeft,
            Action::CollapseRow,
        ),
    ] {
        let shifted = handle_key(KeyEvent::new(key, KeyModifiers::SHIFT), Mode::Normal);
        assert_eq!(shifted, Some(scroll));
        let plain = handle_key(KeyEvent::new(key, KeyModifiers::NONE), Mode::Normal);
        assert_eq!(plain, Some(fold));
    }
}

#[test]
fn a_wide_table_keeps_its_first_column_and_marks_hidden_columns() {
    let mut app = subnets();
    let start = header(&app, 120, "Subnet ID");
    assert!(
        start.contains("Subnet ID ↑") && start.contains("⋮ State"),
        "{start}"
    );
    assert!(start.contains(" »") && !start.contains("« "), "{start}");
    assert!(lines(&app, 120).join("\n").contains("⇧←→ columns"));

    shift(&mut app, KeyCode::Right);
    let moved = header(&app, 120, "Subnet ID");
    assert!(
        moved.contains("Subnet ID ↑"),
        "the first column stays: {moved}"
    );
    assert!(moved.contains("« VPC"), "{moved}");
    assert!(!moved.contains("⋮ State"), "{moved}");

    // Far right: the last column shows and nothing is hidden on the right.
    for _ in 0..40 {
        shift(&mut app, KeyCode::Right);
        header(&app, 120, "Subnet ID");
    }
    let end = header(&app, 120, "Subnet ID");
    assert!(end.contains("Enable DNS64") && !end.contains(" »"), "{end}");
    let offset = app.column_scroll.offset.get();
    shift(&mut app, KeyCode::Right);
    assert_eq!(app.column_scroll.offset.get(), offset, "stops at the end");

    for _ in 0..40 {
        shift(&mut app, KeyCode::Left);
    }
    let back = header(&app, 120, "Subnet ID");
    assert_eq!(back, start, "back to the first columns");
    assert_eq!(app.column_scroll.offset.get(), 0);
}

/// The column names in a header row, in order.
fn names(header: &str) -> Vec<String> {
    header
        .trim_matches(|c: char| c == '│' || c.is_whitespace())
        .split('⋮')
        .map(|name| name.trim().to_string())
        .collect()
}

#[test]
fn ec2_instances_with_every_column_scroll_instead_of_squeezing() {
    let mut app = instances();
    let start = names(&header(&app, 160, "Instance ID"));
    // Each header shows in full: no column is squeezed to a letter.
    assert_eq!(start[..3], ["Instance ID", "Name", "Instance state"]);
    assert!(start.last().unwrap().ends_with(" »"), "{start:?}");
    assert!(!start.iter().any(|name| name.starts_with("« ")));
    assert!(lines(&app, 160).join("\n").contains("⇧←→ columns"));

    shift(&mut app, KeyCode::Right);
    let moved = names(&header(&app, 160, "Instance ID"));
    assert_eq!(moved[..2], ["Instance ID", "« Instance state"]);
    shift(&mut app, KeyCode::Left);
    assert_eq!(names(&header(&app, 160, "Instance ID")), start);
}

#[test]
fn a_table_that_fits_shows_every_column_and_does_not_scroll() {
    let mut app = app(Service::VpcInternetGateways);
    app.internet_gateways_state.list.rows.items = vec![InternetGateway {
        internet_gateway_id: "igw-1".into(),
        ..Default::default()
    }]
    .into();
    crate::vpc::internet_gateways::mark_loaded(&mut app);
    let text = lines(&app, 200).join("\n");
    assert!(!text.contains('«') && !text.contains('»'), "{text}");
    assert!(!text.contains("⇧←→"), "no hint when everything fits");
    shift(&mut app, KeyCode::Right);
    assert_eq!(app.column_scroll.offset.get(), 0);
}

#[test]
fn typing_a_filter_keeps_the_columns_in_place() {
    let mut app = subnets();
    header(&app, 120, "Subnet ID");
    shift(&mut app, KeyCode::Right);
    app.mode = Mode::FilterInput;
    let typing = header(&app, 120, "Subnet ID");
    assert!(typing.contains("« VPC"), "{typing}");
    app.mode = Mode::Normal;
    assert!(header(&app, 120, "Subnet ID").contains("« VPC"));
}

#[test]
fn another_table_starts_at_its_first_columns() {
    let mut app = subnets();
    header(&app, 120, "Subnet ID");
    shift(&mut app, KeyCode::Right);
    shift(&mut app, KeyCode::Right);
    assert!(header(&app, 120, "Subnet ID").contains("« "));

    let ec2 = instances();
    app.ec2_state = ec2.ec2_state;
    app.ec2_visible_column_ids = ec2.ec2_visible_column_ids;
    app.current_service = Service::Ec2Instances;
    let start = header(&app, 160, "Instance ID");
    assert!(start.contains(" »") && !start.contains("« "), "{start}");
    // And back: the subnets start over too.
    app.current_service = Service::VpcSubnets;
    assert!(!header(&app, 120, "Subnet ID").contains("« "));
}

#[test]
fn every_list_wider_than_the_screen_takes_the_keys() {
    let mut covered = Vec::new();
    for (service, seed, _) in crate::inventory::pagination_tests::cases() {
        let mut app = app(service);
        seed(&mut app);
        // Narrow enough that most lists are wider than the screen.
        let start = lines(&app, 40).join("\n");
        if !start.contains(" »") {
            continue;
        }
        assert!(
            app.column_scroll.scrolls(),
            "{}: marks hidden columns but does not scroll",
            service.name()
        );
        shift(&mut app, KeyCode::Right);
        let text = lines(&app, 40).join("\n");
        assert!(
            text.contains("« "),
            "{}: Shift+Right did not scroll",
            service.name()
        );
        covered.push(service.name().to_string());
    }
    assert!(
        covered.iter().any(|name| name.contains("Instances")),
        "{covered:?}"
    );
    assert!(covered.len() >= 35, "{} {covered:?}", covered.len());
}

/// A plain column `.1` cells wide.
struct Wide(&'static str, u16);

impl super::Column<String> for Wide {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        self.0.into()
    }
    fn width(&self) -> u16 {
        self.1
    }
    fn render(&self, item: &String) -> (String, ratatui::style::Style) {
        (item.clone(), ratatui::style::Style::default())
    }
}

/// The header row of a lone table `width` cells wide.
fn table_header(
    columns: &[(&'static str, u16)],
    scroll: &super::ColumnScroll,
    width: u16,
) -> String {
    let columns: Vec<Box<dyn super::Column<String>>> = columns
        .iter()
        .map(|&(name, cells)| Box::new(Wide(name, cells)) as Box<dyn super::Column<String>>)
        .collect();
    let row = "row".to_string();
    let mut terminal = Terminal::new(TestBackend::new(width, 6)).unwrap();
    terminal
        .draw(|frame| {
            super::render_table(
                frame,
                super::TableConfig {
                    items: vec![&row],
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: crate::common::SortDirection::Asc,
                    title: "Rows".into(),
                    area: frame.area(),
                    get_expanded_content: None,
                    is_active: true,
                    column_scroll: Some(scroll),
                    matches: crate::ui::table::Matches::none(),
                    row_scroll: &Default::default(),
                },
            )
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..width).map(|x| buffer[(x, 1)].symbol()).collect()
}

#[test]
fn a_scrolled_column_wider_than_the_row_keeps_both_marks_in_view() {
    let scroll = super::ColumnScroll::default();
    let columns = [
        ("Name", 20),
        ("Description of the resource", 60),
        ("Owner", 10),
    ];
    let start = table_header(&columns, &scroll, 40);
    assert_eq!(start.chars().count(), 40);
    assert!(start.contains("  Name"), "{start}");
    // Shortened so the mark stays in view.
    assert!(
        start.contains("⋮ Description") && start.contains("… »"),
        "{start}"
    );
    assert!(scroll.scrolls());

    scroll.right();
    let moved = table_header(&columns, &scroll, 40);
    assert!(
        moved.contains("  Name") && moved.contains("⋮ « Owner"),
        "{moved}"
    );
    assert!(!moved.contains('»'), "{moved}");
}

#[test]
fn two_columns_that_do_not_fit_both_stay_on_screen() {
    let scroll = super::ColumnScroll::default();
    let header = table_header(&[("Log group", 30), ("Stored bytes", 20)], &scroll, 40);
    assert!(
        header.contains("  Log group") && header.contains("⋮ Stored"),
        "{header}"
    );
    assert!(!header.contains('«') && !header.contains('»'), "{header}");
    assert!(!scroll.scrolls(), "nothing is hidden, so nothing scrolls");
}
