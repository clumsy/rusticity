//! The same App-level contract, checked for each migrated root inventory:
//! SQS queues, Lambda functions and DynamoDB tables. No test makes an AWS
//! request; completions are injected through the real tab-runtime poll.
use crate::{
    app::{App, Service, Tab},
    async_read::ReadStatus,
    keymap::{Action, Mode},
    tab_runtime::{self, status_for, TabId},
};

fn app_with_tab(service: Service) -> (App, TabId) {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service,
        title: service.name().into(),
        breadcrumb: service.name().into(),
    });
    app.current_tab = 0;
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    (app, id)
}

/// The header read time, in place of a clock.
const READ_TIME: &str = "Last read: ";

/// The column header row of the table on screen: the line under its title.
fn column_headers(app: &App) -> String {
    let text = screen(app);
    let lines: Vec<String> = text
        .chars()
        .collect::<Vec<_>>()
        .chunks(200)
        .map(|line| line.iter().collect())
        .collect();
    // The filter box comes first; the table is the last box on screen.
    let title = lines
        .iter()
        .rposition(|l| l.contains("╭─"))
        .expect("a table");
    let headers = lines[title + 1].clone();
    assert!(headers.contains(" ⋮ "), "a header row: {headers}");
    headers
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut t = Terminal::new(TestBackend::new(200, 30)).unwrap();
    t.draw(|f| crate::ui::render(f, app)).unwrap();
    t.backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

macro_rules! inventory_contract {
    (
        $module:ident,
        service: $service:expr,
        state: $state:ident,
        table: $table:ident,
        inventory: $inventory:ident,
        mark_loaded: $mark_loaded:expr,
        row_type: $ty:ty,
        row: $row:expr,
        enter: $enter:expr,
        entered: $entered:expr,
        loading_label: $label:expr,
        empty: $empty:expr,
        // Ctrl+R inside the detail reads the detail again.
        detail_refresh: $detail_refresh:expr $(,)?
    ) => {
        mod $module {
            use super::*;

            fn rows() -> Vec<$ty> {
                vec![$row("alpha"), $row("beta")]
            }

            fn enter(app: &mut App) {
                ($enter)(app)
            }

            fn entered(app: &App) -> bool {
                ($entered)(app)
            }

            async fn finish(app: &mut App, result: Result<Vec<$ty>, String>) {
                assert!(app
                    .$state
                    .$inventory
                    .start_rows_for_test(async move { result }));
                tokio::task::yield_now().await;
                assert!(tab_runtime::poll(app).await);
            }

            #[tokio::test]
            async fn new_tab_queues_a_read_and_loading_never_blocks_or_shows_rows() {
                let (app, id) = app_with_tab($service);
                assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
                assert!(tab_runtime::has_background_work(&app));
                let text = screen(&app);
                assert!(text.contains("Loading…"), "table body says Loading");
                assert!(text.contains($label), "status bar names the read");
                assert!(!text.contains($empty), "never claims empty while loading");
            }

            #[tokio::test]
            async fn success_fills_rows_and_marks_the_tab() {
                let (mut app, id) = app_with_tab($service);
                finish(&mut app, Ok(rows())).await;
                assert!(status_for(&app, id).is_ready());
                assert_eq!(app.$state.$table.items.len(), 2);
                let text = screen(&app);
                assert!(text.contains("alpha") && text.contains("beta"));
                assert!(text.contains(" ✓"));
                assert!(status_for(&app, id).read_at().is_some());
                assert!(text.contains(READ_TIME), "the header shows the read time");
            }

            #[tokio::test]
            async fn empty_success_says_so_only_after_the_read() {
                let (mut app, id) = app_with_tab($service);
                finish(&mut app, Ok(vec![])).await;
                assert!(status_for(&app, id).is_ready());
                assert!(screen(&app).contains($empty));
            }

            #[tokio::test]
            async fn refresh_clears_rows_at_once_and_failure_never_restores_them() {
                let (mut app, id) = app_with_tab($service);
                finish(&mut app, Ok(rows())).await;
                let headers = column_headers(&app);
                app.handle_action(Action::Refresh);
                assert_eq!(column_headers(&app), headers, "headers hold still");
                let text = screen(&app);
                assert!(text.contains("RUSTICITY v"), "the version stays");
                assert!(text.contains("Last read: ____-__-__ __:__:__ (UTC)"));
                assert!(app.$state.$table.items.is_empty());
                assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
                assert!(!screen(&app).contains("alpha"));
                assert!(!app.log_groups_state.loading, "no hidden log-group reload");

                finish(&mut app, Err("AccessDeniedException: denied".into())).await;
                assert_eq!(status_for(&app, id), ReadStatus::Failed);
                assert_eq!(column_headers(&app), headers, "and after a failure");
                let text = screen(&app);
                assert!(text.contains("AccessDeniedException") && !text.contains("alpha"));
                assert!(
                    !text.contains("Last read: ____-__-__ __:__:__ (UTC)")
                        && text.contains(READ_TIME),
                    "a failed read says when it was tried"
                );
                assert!(tab_runtime::read_at_for(&app, id).is_some());
                app.handle_action(Action::Refresh);
                assert!(
                    screen(&app).contains("Last read: ____-__-__ __:__:__ (UTC)"),
                    "nothing while it reads again"
                );
                assert_eq!(app.mode, Mode::Normal, "inline error, no modal focus steal");
            }

            #[tokio::test]
            async fn esc_cancels_a_busy_read_with_a_retry_hint() {
                let (mut app, id) = app_with_tab($service);
                assert!(app.$state.$inventory.start_rows_for_test(async {
                    std::future::pending::<Result<Vec<$ty>, String>>().await
                }));
                app.handle_action(Action::GoBack);
                assert_eq!(status_for(&app, id), ReadStatus::Failed);
                assert!(screen(&app).contains("Cancelled"));
                assert!(!tab_runtime::has_background_work(&app));
            }

            #[tokio::test]
            async fn background_tab_finishes_without_stealing_focus() {
                let (mut app, first) = app_with_tab($service);
                let (tx, rx) = tokio::sync::oneshot::channel();
                assert!(app
                    .$state
                    .$inventory
                    .start_rows_for_test(async move { rx.await.unwrap() }));
                let second = TabId::new();
                app.tabs.push(Tab {
                    id: second,
                    service: $service,
                    title: "Second".into(),
                    breadcrumb: "Second".into(),
                });
                app.current_tab = 1;
                tab_runtime::sync_active(&mut app);
                assert!(matches!(
                    status_for(&app, first),
                    ReadStatus::Loading { .. }
                ));

                tx.send(Ok(rows())).unwrap();
                tokio::task::yield_now().await;
                assert!(Box::pin(tab_runtime::poll(&mut app)).await);
                assert_eq!(app.current_tab, 1);
                assert!(status_for(&app, first).is_ready());
                assert!(
                    app.$state.$table.items.is_empty(),
                    "second tab owns its rows"
                );
                app.handle_action(Action::PrevTab);
                assert_eq!(app.$state.$table.items.len(), 2);
            }

            #[tokio::test]
            async fn refresh_inside_an_entered_detail_keeps_its_rows() {
                let (mut app, id) = app_with_tab($service);
                finish(&mut app, Ok(rows())).await;
                enter(&mut app);
                app.handle_action(Action::Refresh);
                assert!(entered(&app), "still entered");
                assert_eq!(app.$state.$table.items.len(), 2);
                if $detail_refresh {
                    assert!(
                        matches!(status_for(&app, id), ReadStatus::Loading { .. }),
                        "the detail reads again"
                    );
                    assert!(
                        tab_runtime::has_background_work(&app),
                        "and the read is queued"
                    );
                } else {
                    assert!(status_for(&app, id).is_ready(), "no stuck spinner");
                }
            }

            #[tokio::test]
            async fn aws_context_change_drops_rows_and_closes_the_detail() {
                let (mut app, _) = app_with_tab($service);
                finish(&mut app, Ok(rows())).await;
                enter(&mut app);
                app.aws.config.region = "eu-west-1".into();
                Box::pin(tab_runtime::poll(&mut app)).await;
                assert!(app.$state.$table.items.is_empty());
                assert!(!entered(&app));
            }

            #[tokio::test]
            async fn inline_finder_load_is_not_replaced_by_the_queued_read() {
                let (mut app, id) = app_with_tab($service);
                // A finder open loads one row in-line, then marks it loaded.
                app.$state.$table.items = vec![$row("only")].into();
                ($mark_loaded)(&mut app);
                assert!(
                    !Box::pin(tab_runtime::poll(&mut app)).await,
                    "queued read was dropped"
                );
                assert!(status_for(&app, id).is_ready());
                assert!(status_for(&app, id).read_at().is_some(), "read in-line");
                assert_eq!(app.$state.$table.items.len(), 1);
            }
        }
    };
}

fn queue(name: &str) -> crate::sqs::Queue {
    crate::sqs::Queue {
        name: name.into(),
        url: format!("https://sqs.us-east-1.amazonaws.com/123456789012/{name}"),
        ..Default::default()
    }
}

fn function(name: &str) -> crate::lambda::Function {
    crate::lambda::Function {
        name: name.into(),
        arn: format!("arn:aws:lambda:us-east-1:123456789012:function:{name}"),
        description: String::new(),
        package_type: "Zip".into(),
        runtime: "python3.12".into(),
        architecture: String::new(),
        code_size: 0,
        code_sha256: String::new(),
        memory_mb: 128,
        timeout_seconds: 30,
        last_modified: String::new(),
    }
}

fn table(name: &str) -> rusticity_core::dynamodb::DdbTable {
    rusticity_core::dynamodb::DdbTable {
        name: name.into(),
        status: "ACTIVE".into(),
        ..Default::default()
    }
}

fn iam_user(name: &str) -> crate::iam::IamUser {
    crate::iam::IamUser {
        user_name: name.into(),
        arn: format!("arn:aws:iam::123456789012:user/{name}"),
        ..Default::default()
    }
}

fn iam_role(name: &str) -> crate::iam::IamRole {
    crate::iam::IamRole {
        role_name: name.into(),
        arn: format!("arn:aws:iam::123456789012:role/{name}"),
        ..Default::default()
    }
}

fn iam_group(name: &str) -> crate::iam::IamGroup {
    crate::iam::IamGroup {
        group_name: name.into(),
        ..Default::default()
    }
}

inventory_contract!(
    sqs,
    service: Service::SqsQueues,
    state: sqs_state,
    table: queues,
    inventory: inventory,
    mark_loaded: crate::sqs::inventory::mark_loaded,
    row_type: crate::sqs::Queue,
    row: queue,
    enter: |app: &mut App| app.sqs_state.current_queue = Some(app.sqs_state.queues.items[0].url.clone()),
    entered: |app: &App| app.sqs_state.current_queue.is_some(),
    loading_label: "Loading SQS queues",
    empty: "No queues in this Region.",
    detail_refresh: false,
);

inventory_contract!(
    lambda,
    service: Service::LambdaFunctions,
    state: lambda_state,
    table: table,
    inventory: inventory,
    mark_loaded: crate::lambda::inventory::mark_loaded,
    row_type: crate::lambda::Function,
    row: function,
    enter: |app: &mut App| app.lambda_state.current_function = Some("alpha".into()),
    entered: |app: &App| app.lambda_state.current_function.is_some(),
    loading_label: "Loading Lambda functions",
    empty: "No functions in this Region.",
    detail_refresh: true,
);

inventory_contract!(
    dynamodb,
    service: Service::DynamoDbTables,
    state: dynamodb_state,
    table: tables,
    inventory: inventory,
    mark_loaded: crate::dynamodb::inventory::mark_loaded,
    row_type: rusticity_core::dynamodb::DdbTable,
    row: table,
    enter: |app: &mut App| app.dynamodb_state.current_table = Some("alpha".into()),
    entered: |app: &App| app.dynamodb_state.current_table.is_some(),
    loading_label: "Loading DynamoDB tables",
    empty: "No tables in this Region.",
    detail_refresh: false,
);

inventory_contract!(
    iam_users,
    service: Service::IamUsers,
    state: iam_state,
    table: users,
    inventory: users_inventory,
    mark_loaded: |app: &mut App| crate::iam::inventory::mark_loaded(app, Service::IamUsers),
    row_type: crate::iam::IamUser,
    row: iam_user,
    enter: |app: &mut App| app.iam_state.current_user = Some("alpha".into()),
    entered: |app: &App| app.iam_state.current_user.is_some(),
    loading_label: "Loading IAM users",
    empty: "No users in this account.",
    detail_refresh: true,
);

inventory_contract!(
    iam_roles,
    service: Service::IamRoles,
    state: iam_state,
    table: roles,
    inventory: roles_inventory,
    mark_loaded: |app: &mut App| crate::iam::inventory::mark_loaded(app, Service::IamRoles),
    row_type: crate::iam::IamRole,
    row: iam_role,
    enter: |app: &mut App| app.iam_state.current_role = Some("alpha".into()),
    entered: |app: &App| app.iam_state.current_role.is_some(),
    loading_label: "Loading IAM roles",
    empty: "No roles in this account.",
    detail_refresh: true,
);

inventory_contract!(
    iam_groups,
    service: Service::IamUserGroups,
    state: iam_state,
    table: groups,
    inventory: groups_inventory,
    mark_loaded: |app: &mut App| crate::iam::inventory::mark_loaded(app, Service::IamUserGroups),
    row_type: crate::iam::IamGroup,
    row: iam_group,
    enter: |app: &mut App| app.iam_state.current_group = Some("alpha".into()),
    entered: |app: &App| app.iam_state.current_group.is_some(),
    loading_label: "Loading IAM user groups",
    empty: "No user groups in this account.",
    detail_refresh: true,
);

fn log_group(name: &str) -> rusticity_core::LogGroup {
    rusticity_core::LogGroup {
        name: name.into(),
        creation_time: None,
        stored_bytes: None,
        retention_days: None,
        log_class: None,
        arn: None,
        log_group_arn: None,
        deletion_protection_enabled: None,
        kms_key_id: None,
        metric_filter_count: None,
        ..Default::default()
    }
}

inventory_contract!(
    log_groups,
    service: Service::CloudWatchLogGroups,
    state: log_groups_state,
    table: log_groups,
    inventory: inventory,
    mark_loaded: crate::cw::log_group_inventory::mark_loaded,
    row_type: rusticity_core::LogGroup,
    row: log_group,
    enter: |app: &mut App| app.view_mode = crate::app::ViewMode::Detail,
    entered: |app: &App| app.view_mode == crate::app::ViewMode::Detail,
    loading_label: "Loading log groups",
    empty: "No log groups in this Region.",
    detail_refresh: false,
);
