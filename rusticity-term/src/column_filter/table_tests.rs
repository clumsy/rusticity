//! `column:value` terms through the tables that read them: a spec table on
//! screen with its marks, the shared marks and tags, a term on a hidden
//! column, and the tables that filter rows of their own (Lambda, SQS, S3,
//! API Gateway trees, log events, DynamoDB items). The Lambda and SQS tests
//! also guard that the rows on screen are the rows Enter and `y` act on. No
//! test makes an AWS request.
use crate::app::{App, Service};
use crate::keymap::{Action, Mode};
use crate::ui::table::Matches;
use ratatui::{
    backend::TestBackend,
    buffer::Buffer,
    style::{Color, Modifier, Style},
    Terminal,
};

fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

fn draw(app: &App) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(220, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal.backend().buffer().clone()
}

fn lines(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Which chars of `word` show as a filter match on the line holding `row`:
/// the first place on that line it shows, at or after `after`.
fn marks(buffer: &Buffer, row: &str, word: &str, after: usize) -> Vec<bool> {
    let y = lines(buffer)
        .iter()
        .position(|line| line.contains(row))
        .unwrap_or_else(|| panic!("no row {row}"));
    let cells: Vec<_> = (0..buffer.area.width)
        .map(|x| &buffer[(x, y as u16)])
        .collect();
    let word: Vec<String> = word.chars().map(String::from).collect();
    let x = (after..cells.len())
        .find(|x| {
            word.iter()
                .enumerate()
                .all(|(i, c)| cells.get(x + i).is_some_and(|cell| cell.symbol() == c))
        })
        .unwrap_or_else(|| panic!("no {word:?} on the row {row}"));
    (x..x + word.len())
        .map(|x| cells[x].modifier.contains(Modifier::REVERSED) && cells[x].fg == Color::Yellow)
        .collect()
}

#[test]
fn a_term_keeps_rows_whose_column_holds_it_and_marks_only_that_column() {
    use rusticity_core::ecs::EcsCluster;
    let cluster = |name: &str, providers: &[&str]| EcsCluster {
        name: name.into(),
        arn: format!("arn:aws:ecs:us-east-2:123456789012:cluster/{name}"),
        status: "ACTIVE".into(),
        capacity_providers: providers.iter().map(|p| p.to_string()).collect(),
        strategy: providers.iter().map(|p| (p.to_string(), 0, 1)).collect(),
        ..Default::default()
    };
    let mut app = app(Service::EcsClusters);
    app.ecs_state.list.rows.items = vec![
        cluster("a-batch", &["FARGATE_SPOT"]),
        cluster("spot-web", &["FARGATE"]),
        cluster("spot-batch", &["FARGATE_SPOT"]),
    ]
    .into();
    crate::ecs::mark_loaded(&mut app);
    let names = |app: &App| -> Vec<String> {
        app.ecs_state
            .list
            .filtered()
            .iter()
            .map(|c| c.name.clone())
            .collect()
    };
    for (filter, kept) in [
        (
            "Capacity provider strategy:spot",
            vec!["a-batch", "spot-batch"],
        ),
        // The header in any case, with free text before the term.
        (
            "batch capacity PROVIDER strategy:SPOT",
            vec!["a-batch", "spot-batch"],
        ),
        ("web capacity provider strategy:spot", vec![]),
        // Read as free text, `spot` is in any column.
        ("spot", vec!["a-batch", "spot-batch", "spot-web"]),
        // No column is named `web`: free text, colon included.
        ("web:x", vec![]),
    ] {
        app.ecs_state.list.rows.filter = filter.into();
        assert_eq!(names(&app), kept, "{filter}");
    }

    app.ecs_state.list.rows.filter = "Capacity provider strategy:spot".into();
    let screen = draw(&app);
    assert!(lines(&screen).iter().any(|l| l.contains("Clusters (2/3)")));
    // `spot-batch` is not the selected row. Its name holds `spot` and is
    // not marked; its strategy marks it.
    assert_eq!(marks(&screen, "spot-batch", "spot-batch", 0), [false; 10]);
    assert_eq!(
        marks(&screen, "spot-batch", "FARGATE_SPOT", 0),
        [[false; 8].as_slice(), &[true; 4]].concat()
    );
}

/// The texts `matches` marks in `text`.
fn marked(matches: &Matches, text: &str) -> Vec<String> {
    matches
        .spans(text, Style::default())
        .into_iter()
        .filter(|span| span.style == crate::ui::styles::filter_match())
        .map(|span| span.content.to_string())
        .collect()
}

#[test]
fn a_term_on_a_hidden_column_still_marks_the_free_text_on_screen() {
    // IAM Roles hide Path until it is chosen: its term filters the rows,
    // and the free text before it still marks the role names.
    let role = |name: &str, path: &str| crate::iam::IamRole {
        role_name: name.into(),
        path: path.into(),
        arn: format!("arn:aws:iam::123456789012:role{path}{name}"),
        ..Default::default()
    };
    let mut app = app(Service::IamRoles);
    app.iam_state.roles.items = vec![
        role("LambdaAdmin", "/"),
        role("Deploy", "/service-role/"),
        role("LambdaExec", "/service-role/"),
    ]
    .into();
    crate::iam::inventory::mark_loaded(&mut app, Service::IamRoles);
    let path = crate::iam::RoleColumn::Path.id();
    assert!(!app.iam_role_visible_column_ids.contains(&path));
    app.iam_state.roles.filter = "lambda path:/service-role/".into();
    let screen = draw(&app);
    assert!(
        lines(&screen).iter().any(|l| l.contains("Roles (1/")),
        "shown of read"
    );
    assert_eq!(marks(&screen, "LambdaExec", "Lambda", 0), [true; 6]);
    assert_eq!(marks(&screen, "LambdaExec", "Exec", 0), [false; 4]);
}

#[test]
fn the_shared_marks_put_a_term_in_its_own_column_and_free_text_in_all() {
    let marks = Matches::text("web type:a")
        .headed(["Name", "Type"])
        .columns();
    assert_eq!(marked(marks.column(0), "a-web"), ["web"]);
    assert_eq!(marked(marks.column(1), "A web"), ["A", "web"]);
    assert_eq!(marks.labeled("TYPE"), marks.column(1));
    assert_eq!(marked(marks.labeled("Other"), "a web"), ["web"]);

    // The log events filter: its free text in the case typed, a term in any.
    let marks = Matches::exact("Err timestamp:12-08")
        .headed(["Timestamp", "Message"])
        .columns();
    assert_eq!(marked(marks.column(1), "Err err"), ["Err"]);
    assert_eq!(marked(marks.column(0), "2026-12-08 Err"), ["12-08", "Err"]);

    // Text that names no column marks as before, in every column.
    let columns = Matches::text("10:30").headed(["Name", "Type"]).columns();
    assert_eq!(marked(columns.column(1), "at 10:30"), ["10:30"]);
    assert_eq!(marked(columns.labeled("Name"), "10:30"), ["10:30"]);

    // A filter read over no columns, as a picker reads it: the whole text.
    let picker = Matches::text("type:a").columns();
    assert_eq!(marked(picker.labeled("Type"), "type:a a"), ["type:a"]);
}

#[test]
fn a_term_on_a_hidden_column_leaves_the_free_text_marked() {
    // Path is a column of the table, hidden: the term names it, so the
    // free text around it still marks the columns on screen.
    let marks = Matches::text("lambda path:/service-role/")
        .headed(["Role name", "Path", "Description"])
        .columns();
    assert_eq!(
        marked(marks.labeled("Role name"), "Lambda-exec"),
        ["Lambda"]
    );
    assert_eq!(
        marked(marks.labeled("Description"), "/service-role/"),
        [] as [&str; 0]
    );
    assert_eq!(
        marked(marks.labeled("Path"), "/service-role/"),
        ["/service-role/"]
    );

    // A spec table names a column by its label or its id.
    let marks = Matches::text("www routing policy:weighted")
        .named([(0, "Record name"), (1, "Policy"), (1, "Routing policy")])
        .columns();
    assert_eq!(
        marked(marks.labeled("Record name"), "www.example.com"),
        ["www"]
    );
    assert_eq!(marked(marks.labeled("Policy"), "Weighted"), ["Weighted"]);
}

#[test]
fn the_shared_tags_read_key_and_value_terms() {
    use crate::tags::{filtered, TagSort};
    let tags = vec![
        ("team".to_string(), "web".to_string()),
        ("web".to_string(), "x".to_string()),
    ];
    let keys = |filter: &str| -> Vec<String> {
        filtered(&tags, filter, TagSort::Key)
            .iter()
            .map(|t| t.0.clone())
            .collect()
    };
    assert_eq!(keys("web"), ["team", "web"]);
    assert_eq!(keys("key:web"), ["web"]);
    assert_eq!(keys("value:web"), ["team"]);
    assert_eq!(keys("Key:te Value:we"), ["team"]);
}

fn function(name: &str, runtime: &str, last_modified: &str) -> crate::lambda::Function {
    crate::lambda::Function {
        name: name.into(),
        arn: format!("arn:aws:lambda:us-east-2:123456789012:function:{name}"),
        runtime: runtime.into(),
        last_modified: last_modified.into(),
        ..Default::default()
    }
}

#[test]
fn lambda_functions_show_the_order_enter_opens() {
    // Since a1713d07 the list drew its rows in read order while Enter and
    // `y` used the order chosen in Sort by.
    let mut app = app(Service::LambdaFunctions);
    app.lambda_state.table.items = vec![
        function("zeta", "python3.12", "2026-12-02T00:00:00Z"),
        function("alpha", "nodejs22.x", "2026-12-01T00:00:00Z"),
    ]
    .into();
    crate::lambda::inventory::mark_loaded(&mut app);
    assert!(crate::sort::tables::choose(
        &mut app,
        Service::LambdaFunctions,
        "column.lambda.function.name"
    ));
    let screen = lines(&draw(&app));
    let row = |name: &str| screen.iter().position(|l| l.contains(name)).unwrap();
    assert!(row("alpha") < row("zeta"), "by name: {screen:#?}");
    app.handle_action(Action::Select);
    assert_eq!(
        app.lambda_state.current_function.as_deref(),
        Some("alpha"),
        "the highlighted row"
    );

    let mut app = self::app(Service::LambdaFunctions);
    app.lambda_state.table.items = vec![
        function("zeta", "python3.12", "2026-12-02T00:00:00Z"),
        function("alpha", "nodejs22.x", "2026-12-01T00:00:00Z"),
    ]
    .into();
    app.lambda_state.table.filter = "runtime:python".into();
    let names: Vec<&str> = crate::ui::lambda::filtered_lambda_functions(&app)
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["zeta"]);
}

fn version(number: &str, aliases: &str, description: &str) -> crate::lambda::Version {
    crate::lambda::Version {
        version: number.into(),
        aliases: aliases.into(),
        description: description.into(),
        last_modified: String::new(),
        architecture: "X86_64".into(),
        ..Default::default()
    }
}

fn alias(name: &str, versions: &str) -> crate::lambda::Alias {
    crate::lambda::Alias {
        name: name.into(),
        versions: versions.into(),
        description: String::new(),
        ..Default::default()
    }
}

#[test]
fn lambda_versions_and_aliases_open_the_row_their_filter_shows() {
    use crate::ui::lambda::{filtered_aliases, filtered_versions, DetailTab};
    let mut app = app(Service::LambdaFunctions);
    app.lambda_state.current_function = Some("web".into());
    app.lambda_state.detail_tab = DetailTab::Versions;
    app.lambda_state.version_table.items = vec![
        version("1", "", "first"),
        version("2", "live", "canary build"),
    ]
    .into();
    for (filter, kept) in [
        // The description alone holds it: Enter used to read only the
        // version and its aliases, and opened nothing.
        ("canary", vec!["2"]),
        ("description:canary", vec!["2"]),
        ("aliases:live version:2", vec!["2"]),
        ("version:3", vec![]),
    ] {
        app.lambda_state.version_table.filter = filter.into();
        let shown: Vec<&str> = filtered_versions(&app)
            .iter()
            .map(|v| v.version.as_str())
            .collect();
        assert_eq!(shown, kept, "{filter}");
    }
    app.lambda_state.version_table.filter = "canary".into();
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_version.as_deref(), Some("2"));

    // The page of version 2 lists its aliases only, the filter on top.
    app.lambda_state.alias_table.items =
        vec![alias("live", "2"), alias("old", "1"), alias("lime", "2")].into();
    let shown = |app: &App| -> Vec<String> {
        filtered_aliases(app)
            .iter()
            .map(|a| a.name.clone())
            .collect()
    };
    assert_eq!(shown(&app), ["live", "lime"]);
    app.lambda_state.alias_table.filter = "name:liv".into();
    assert_eq!(shown(&app), ["live"]);
}

fn queue(name: &str, kind: &str) -> crate::sqs::queue::Queue {
    crate::sqs::queue::Queue {
        name: name.into(),
        url: format!("https://sqs.us-east-2.amazonaws.com/123456789012/{name}"),
        queue_type: kind.into(),
        ..Default::default()
    }
}

#[test]
fn sqs_terms_filter_the_rows_read_and_enter_sends_only_the_prefix() {
    let mut app = app(Service::SqsQueues);
    app.sqs_state.queues.items = vec![
        queue("orders.fifo", "FIFO"),
        queue("orders", "Standard"),
        queue("billing", "Standard"),
    ]
    .into();
    crate::sqs::inventory::mark_loaded(&mut app);
    app.sqs_state.queues.filter = "orders type:fifo".into();
    let shown: Vec<String> = crate::ui::sqs::visible_queues(&app)
        .iter()
        .map(|q| q.name.clone())
        .collect();
    assert_eq!(shown, ["orders.fifo"]);
    app.mode = Mode::FilterInput;
    app.sqs_state.input_focus = crate::common::InputFocus::Filter;
    app.handle_action(Action::ApplyFilter);
    assert_eq!(app.sqs_state.queue_prefix, "orders");
}

#[test]
fn sqs_y_copies_the_arn_of_the_highlighted_queue() {
    // Since a1713d07 the list showed the order chosen while `y` read the
    // queues in read order.
    let mut app = app(Service::SqsQueues);
    app.sqs_state.queues.items = vec![queue("zeta", "Standard"), queue("alpha", "Standard")].into();
    crate::sqs::inventory::mark_loaded(&mut app);
    let first = crate::ui::sqs::visible_queues(&app)[0].name.clone();
    app.handle_action(Action::Yank);
    let mut copied = String::new();
    app.clipboard
        .complete_with(&Buffer::empty(Default::default()), |text| {
            copied = text;
            Ok(())
        });
    assert_eq!(
        copied,
        format!("arn:aws:sqs:us-east-2:123456789012:{first}")
    );
    assert_eq!(first, "alpha", "by name");
}

#[test]
fn s3_buckets_and_objects_read_terms_on_the_cells_they_show() {
    use crate::s3::{Bucket, Object};
    let bucket = |name: &str, region: &str| Bucket {
        name: name.into(),
        region: region.into(),
        creation_date: "2026-01-02T03:04:05Z".into(),
    };
    let buckets = vec![
        bucket("logs", "us-east-2"),
        bucket("site", "eu-west-1"),
        bucket("east-archive", ""),
    ];
    let names = |filter: &str| -> Vec<String> {
        crate::ui::s3::filtered_buckets(&buckets, filter)
            .iter()
            .map(|b| b.name.clone())
            .collect()
    };
    assert_eq!(names("region:us-east"), ["logs"]);
    // An unread Region shows as `?`, and the date as the list shows it.
    assert_eq!(names("region:?"), ["east-archive"]);
    assert_eq!(
        names("creation date:2026-01-02 03:04"),
        ["logs", "site", "east-archive"]
    );
    assert_eq!(names("east"), ["east-archive"], "free text: the name only");

    let mut app = app(Service::S3Buckets);
    let object = |key: &str, folder: bool, storage: &str| Object {
        key: key.into(),
        size: if folder { 0 } else { 2048 },
        last_modified: String::new(),
        is_prefix: folder,
        storage_class: storage.into(),
    };
    app.s3_state.objects = vec![
        object("logs/", true, ""),
        object("logs.txt", false, "GLACIER"),
        object("readme.md", false, "STANDARD"),
    ];
    let keys = |app: &App| -> Vec<String> {
        crate::s3::object::visible_objects(&app.s3_state)
            .iter()
            .map(|o| o.key.clone())
            .collect()
    };
    app.s3_state.object_filter = "logs type:folder".into();
    assert_eq!(keys(&app), ["logs/"]);
    app.s3_state.object_filter = "storage class:glacier".into();
    assert_eq!(keys(&app), ["logs.txt"]);
    app.s3_state.object_filter = "size:2".into();
    assert_eq!(keys(&app), ["logs.txt", "readme.md"]);
}

#[test]
fn an_api_gateway_tree_keeps_a_term_match_with_its_parents() {
    use crate::apig::resource::Resource;
    let resource = |id: &str, path: &str, parent: Option<&str>| Resource {
        id: id.into(),
        path: path.into(),
        parent_id: parent.map(str::to_string),
        methods: vec!["_has_children".into()],
        display_name: path.rsplit('/').next().unwrap_or(path).to_string(),
        arn: format!("arn:aws:apigateway:us-east-2::/restapis/api/resources/{id}"),
    };
    let roots = vec![resource("root", "/", None)];
    let children = std::collections::HashMap::from([(
        "root".to_string(),
        vec![
            resource("abc123", "/users", Some("root")),
            resource("def456", "/orders", Some("root")),
        ],
    )]);
    let (items, kept) = crate::ui::apig::filter_tree_items(&roots, &children, "id:abc");
    assert_eq!(items.len(), 1, "the root stays for its child");
    let ids: Vec<&str> = kept["root"].iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["abc123"]);
    let (items, _) = crate::ui::apig::filter_tree_items(&roots, &children, "id:zzz");
    assert!(items.is_empty());
}

#[test]
fn log_events_keep_their_case_for_free_text_and_read_terms_in_any() {
    use chrono::TimeZone;
    let mut app = app(Service::CloudWatchLogGroups);
    let at = |day: u32| {
        chrono::Utc
            .with_ymd_and_hms(2026, 12, day, 10, 0, 0)
            .unwrap()
    };
    let event = |day: u32, message: &str| rusticity_core::LogEvent {
        timestamp: at(day),
        message: message.into(),
        ingestion_time: None,
    };
    app.log_groups_state.log_events = vec![event(7, "Error: disk"), event(8, "error: net")];
    let messages = |app: &App| -> Vec<String> {
        crate::ui::cw::logs::filtered_log_events(app)
            .iter()
            .map(|e| e.message.clone())
            .collect()
    };
    app.log_groups_state.event_filter = "Error".into();
    assert_eq!(messages(&app), ["Error: disk"], "in the case typed");
    app.log_groups_state.event_filter = "timestamp:2026-12-08".into();
    assert_eq!(messages(&app), ["error: net"]);
    app.log_groups_state.event_filter = "MESSAGE:NET".into();
    assert_eq!(messages(&app), ["error: net"], "a term in any case");
}

#[test]
fn dynamodb_items_name_their_attributes_as_columns() {
    use rusticity_core::dynamodb::DdbItem;
    let item = |pairs: &[(&str, &str)]| DdbItem {
        attributes: pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    let mut app = app(Service::DynamoDbTables);
    app.dynamodb_state.items.items = vec![
        item(&[("id", "1"), ("status", "ACTIVE"), ("note", "status page")]),
        item(&[("id", "2"), ("status", "PAUSED"), ("note", "active later")]),
    ]
    .into();
    let ids = |app: &App| -> Vec<String> {
        crate::ui::dynamodb::filtered_items(app)
            .iter()
            .map(|i| i.get("id").to_string())
            .collect()
    };
    app.dynamodb_state.item_filter = "status:active".into();
    assert_eq!(ids(&app), ["1"]);
    app.dynamodb_state.item_filter = "active".into();
    assert_eq!(ids(&app), ["1", "2"], "free text: every attribute");
}

/// Type `text` with the keys, as the filter line on screen receives them.
fn typed(app: &mut App, text: &str) {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for c in text.chars() {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        if let Some(action) = crate::keymap::handle_key(key, app.mode) {
            app.handle_action(action);
        }
    }
}

#[test]
fn a_space_types_into_the_text_filter_of_every_kind_of_table() {
    // Space toggles the control with focus; in the text filter it is a
    // space, as headers such as `Stack Name` hold spaces. Lists are checked
    // by `inventory::column_filter_tests`; these are tables of pages.
    use crate::app::ViewMode;
    use crate::common::InputFocus;
    /// A table: its name, its service, how to show it, and its filter text.
    type Case = (&'static str, Service, fn(&mut App), fn(&App) -> String);
    let cases: Vec<Case> = vec![
        (
            "Lambda versions",
            Service::LambdaFunctions,
            |a| {
                a.lambda_state.current_function = Some("web".into());
                a.lambda_state.detail_tab = crate::ui::lambda::DetailTab::Versions;
                a.lambda_state.version_input_focus = InputFocus::Filter;
            },
            |a| a.lambda_state.version_table.filter.clone(),
        ),
        (
            "CloudFormation resources",
            Service::CloudFormationStacks,
            |a| {
                a.cfn_state.current_stack = Some("app".into());
                a.cfn_state.detail_tab = crate::ui::cfn::DetailTab::Resources;
                a.cfn_state.resources_input_focus = InputFocus::Filter;
                // The list keeps its focus on a control.
                a.cfn_state.input_focus = crate::ui::cfn::VIEW_NESTED;
            },
            |a| a.cfn_state.resources.filter.clone(),
        ),
        (
            "CloudWatch log streams",
            Service::CloudWatchLogGroups,
            |a| {
                a.view_mode = ViewMode::Detail;
                a.log_groups_state.detail_tab = crate::ui::cw::logs::DetailTab::LogStreams;
                a.log_groups_state.input_focus = InputFocus::Filter;
            },
            |a| a.log_groups_state.stream_filter.clone(),
        ),
        (
            "EC2 instance tags",
            Service::Ec2Instances,
            |a| {
                a.ec2_state.current_instance = Some("i-1".into());
                a.ec2_state.detail_tab = crate::ui::ec2::DetailTab::Tags;
                a.ec2_state.input_focus = InputFocus::Filter;
            },
            |a| a.ec2_state.tags.filter.clone(),
        ),
        (
            "SQS queue tags",
            Service::SqsQueues,
            |a| {
                a.sqs_state.current_queue = Some("https://sqs/q".into());
                a.sqs_state.detail_tab = crate::ui::sqs::QueueDetailTab::Tagging;
                a.sqs_state.input_focus = InputFocus::Filter;
            },
            |a| a.sqs_state.tags.filter.clone(),
        ),
        (
            "S3 objects",
            Service::S3Buckets,
            |a| a.s3_state.current_bucket = Some("logs".into()),
            |a| a.s3_state.object_filter.clone(),
        ),
    ];
    let mut failures = Vec::new();
    for (name, service, set, seen) in cases {
        let mut app = app(service);
        set(&mut app);
        app.mode = Mode::FilterInput;
        typed(&mut app, "a b");
        if seen(&app) != "a b" {
            failures.push(format!("{name}: {:?}", seen(&app)));
        }
    }

    // The log events filter has its own mode.
    let mut app = app(Service::CloudWatchLogGroups);
    app.view_mode = ViewMode::Events;
    app.mode = Mode::EventFilterInput;
    typed(&mut app, "a b");
    if app.log_groups_state.event_filter != "a b" {
        failures.push(format!(
            "log events: {:?}",
            app.log_groups_state.event_filter
        ));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn space_still_toggles_the_control_with_focus() {
    use crate::common::InputFocus;
    let mut app = app(Service::CloudWatchLogGroups);
    app.mode = Mode::FilterInput;
    app.log_groups_state.input_focus = InputFocus::Checkbox("ExactMatch");
    typed(&mut app, " ");
    assert!(app.log_groups_state.exact_match);
    assert_eq!(app.log_groups_state.log_groups.filter, "");

    let mut app = self::app(Service::CloudFormationStacks);
    app.mode = Mode::FilterInput;
    app.cfn_state.input_focus = crate::ui::cfn::VIEW_NESTED;
    let nested = app.cfn_state.view_nested;
    typed(&mut app, " ");
    assert_ne!(app.cfn_state.view_nested, nested);
    assert_eq!(app.cfn_state.table.filter, "");
}

fn cloudtrail_event(name: &str, user: &str) -> crate::cloudtrail::CloudTrailEvent {
    crate::cloudtrail::CloudTrailEvent {
        event_name: name.into(),
        username: user.into(),
        event_id: format!("{name}-{user}"),
        ..Default::default()
    }
}

#[test]
fn cloudtrail_terms_filter_the_events_read_and_enter_looks_up_the_free_text() {
    use crate::cloudtrail::history::EventLookup;
    let mut app = app(Service::CloudTrailEvents);
    app.cloudtrail_state.table.items = vec![
        cloudtrail_event("ConsoleLogin", "bob"),
        cloudtrail_event("ConsoleLogin", "alice"),
        cloudtrail_event("GetObject", "alice"),
    ]
    .into();
    app.cloudtrail_state.table.filter = "consolelogin user name:ali".into();
    let shown: Vec<String> = crate::ui::cloudtrail::filtered_events(&app)
        .iter()
        .map(|e| e.event_id.clone())
        .collect();
    assert_eq!(shown, ["ConsoleLogin-alice"]);

    // Enter opens the row on screen. Since 934c01b8 the table drew the
    // events its text kept while Enter counted every event read.
    app.handle_action(Action::Select);
    let opened = app
        .cloudtrail_state
        .current_event
        .as_ref()
        .map(|e| e.event_id.as_str());
    assert_eq!(opened, Some("ConsoleLogin-alice"));

    // Enter in the filter looks up the free text alone: AWS takes one name.
    let mut app = self::app(Service::CloudTrailEvents);
    app.mode = Mode::FilterInput;
    app.cloudtrail_state.input_focus = crate::common::InputFocus::Filter;
    app.cloudtrail_state.table.filter = "ConsoleLogin user name:alice".into();
    app.handle_action(Action::ApplyFilter);
    assert!(matches!(
        &app.cloudtrail_state.lookup,
        Some(EventLookup::EventName(name)) if name == "ConsoleLogin"
    ));
    app.cloudtrail_state.lookup = None;
    app.mode = Mode::FilterInput;
    app.cloudtrail_state.table.filter = "user name:alice".into();
    app.handle_action(Action::ApplyFilter);
    assert!(app.cloudtrail_state.lookup.is_none(), "no name to look up");
}

#[test]
fn cloudformation_parameters_show_the_rows_their_filter_keeps() {
    // The table drew its own filter, which read no terms.
    use rusticity_core::cfn::StackParameter;
    let mut app = app(Service::CloudFormationStacks);
    app.cfn_state.current_stack = Some("app".into());
    app.cfn_state.detail_tab = crate::ui::cfn::DetailTab::Parameters;
    let parameter = |key: &str, value: &str| StackParameter {
        key: key.into(),
        value: value.into(),
        resolved_value: String::new(),
    };
    app.cfn_state.parameters.items =
        vec![parameter("Env", "prod"), parameter("ProdBucket", "logs")].into();
    app.cfn_state.parameters.filter = "value:prod".into();
    let mut terminal = Terminal::new(TestBackend::new(160, 12)).unwrap();
    terminal
        .draw(|f| crate::ui::cfn::render_parameters(f, &app, f.area()))
        .unwrap();
    let screen = lines(terminal.backend().buffer());
    assert!(screen.iter().any(|l| l.contains("Env")), "{screen:#?}");
    assert!(
        !screen.iter().any(|l| l.contains("ProdBucket")),
        "{screen:#?}"
    );
}

#[test]
fn a_log_group_tags_filter_takes_text_and_terms() {
    // `i` focused the Tags filter of a log group, which no key reached
    // since 49cd913a.
    use crate::app::ViewMode;
    let mut app = app(Service::CloudWatchLogGroups);
    app.view_mode = ViewMode::Detail;
    app.log_groups_state.detail_tab = crate::ui::cw::logs::DetailTab::Tags;
    app.log_groups_state.tags.items = vec![
        ("team".to_string(), "web".to_string()),
        ("web".to_string(), "x".to_string()),
    ]
    .into();
    app.handle_action(Action::StartFilter);
    typed(&mut app, "key:web");
    assert_eq!(app.log_groups_state.tags.filter, "key:web");
    let screen = lines(&draw(&app));
    assert!(
        screen.iter().any(|l| l.contains("Tags (1/2)")),
        "{screen:#?}"
    );
}
