use super::*;
use crate::{
    common::PageSize,
    keymap::handle_key,
    preferences::{bindings, PreferenceRow},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};
use rusticity_core::sns::topic::DeliveryLogging;
const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:chosen";
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.current_service = Service::SnsTopics;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.tabs.push(crate::app::Tab {
        id: crate::tab_runtime::TabId::new(),
        service: app.current_service,
        title: app.current_service.name().into(),
        breadcrumb: app.current_service.name().into(),
    });
    app.aws.config.account_id = "123456789012".into();
    app.sns_state.topics.items = vec![
        SnsTopic::from_arn("arn:aws:sns:us-east-1:123456789012:other").unwrap(),
        SnsTopic::from_arn(TOPIC).unwrap(),
    ]
    .into();
    app.sns_state.topics.filter = "CHOSEN".into();
    app
}
fn press(app: &mut App, key: KeyCode, mods: KeyModifiers) {
    if let Some(action) = handle_key(KeyEvent::new(key, mods), app.mode) {
        app.handle_action(action);
    }
}
fn open(app: &mut App) {
    press(app, KeyCode::Enter, KeyModifiers::NONE);
}
fn row(i: usize) -> SnsSubscription {
    SnsSubscription {
        subscription_arn: format!("{TOPIC}:{i:08}-1111-1111-1111-111111111111"),
        topic_arn: TOPIC.into(),
        protocol: "email".into(),
        endpoint: format!("user{i:03}@example.invalid"),
        owner: "123456789012".into(),
        status: "Confirmed".into(),
    }
}
async fn finish(app: &mut App, result: Result<Vec<SnsSubscription>, String>) {
    let topic = app.sns_state.subscriptions.topic.as_ref().unwrap().clone();
    let scope = scope(app, &topic);
    let detail = detail_scope(app, &topic);
    let state = &mut app.sns_state.subscriptions;
    state.read.request(scope);
    assert!(state.read.start(async move { result }));
    // The topic read never ends here, so no request leaves the test.
    if state
        .detail
        .as_ref()
        .is_none_or(|read| !read.matches_scope(&detail))
    {
        state.request_detail(detail.clone());
    }
    state
        .detail
        .as_mut()
        .unwrap()
        .drive(&detail, "SNS topic read failed", std::future::pending)
        .await;
    tokio::task::yield_now().await;
    assert!(poll(app).await);
}
/// A view whose topic-scoped read has completed with 25 rows (status Ready).
/// Synchronous tests build it by driving a real local completion — no AWS and
/// no hand-set flags, so `read_status()` is genuinely Ready as in production.
fn loaded() -> App {
    let mut app = app();
    open(&mut app);
    let rows: Vec<SnsSubscription> = (0..25).rev().map(row).collect();
    let topic = app.sns_state.subscriptions.topic.as_ref().unwrap().clone();
    let scope = scope(&app, &topic);
    let state = &mut app.sns_state.subscriptions;
    state.read = AsyncRead::resolved(scope, true);
    state.table.loading = false;
    state.table.items = rows.into();
    state.table.reset();
    state.error = None;
    app
}
fn screen(app: &App, width: u16, height: u16) -> String {
    let mut t = Terminal::new(TestBackend::new(width, height)).unwrap();
    t.draw(|f| ui::render(f, app)).unwrap();
    t.backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}
fn prefs(app: &App) -> crate::preferences::Preferences {
    bindings::model_for(app, Service::SnsTopics)
}

#[test]
fn enter_uses_filtered_topic_and_escape_keeps_topics_filter_selection_and_preferences() {
    let mut app = app();
    app.sns_state.topics.expanded_item = Some(0);
    assert!(screen(&app, 240, 40).contains("topic details"));
    open(&mut app);
    assert_eq!(
        app.sns_state.subscriptions.topic.as_ref().unwrap().arn,
        TOPIC
    );
    assert!(app.sns_state.subscriptions.table.loading);
    assert!(!app.sns_state.topics.loading);
    // The topic page: Subscriptions is its first tab, not a level.
    assert!(
        app.breadcrumbs().ends_with("chosen"),
        "{}",
        app.breadcrumbs()
    );
    let text = screen(&app, 240, 40);
    assert!(text.contains("Details"));
    assert!(text.contains("Loading subscriptions"));
    assert!(!text.contains("No subscriptions for this topic"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.sns_state.subscriptions.topic.is_none());
    assert!(!app.sns_state.subscriptions.busy());
    assert_eq!(app.sns_state.topics.filter, "CHOSEN");
    assert_eq!(app.sns_state.topics.expanded_item, Some(0));
}
#[test]
fn filter_pagination_expansion_and_preferences_use_shared_active_table() {
    let mut app = loaded();
    app.sns_state.subscriptions.table.page_size = PageSize::Ten;
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    open(&mut app);
    assert_eq!(app.sns_state.subscriptions.table.expanded_item, Some(1));
    press(&mut app, KeyCode::Char('i'), KeyModifiers::NONE);
    for c in "EMAIL".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(filtered(&app).len(), 25);
    assert!(app.sns_state.subscriptions.table.expanded_item.is_none());
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(
        app.sns_state.subscriptions.input_focus,
        InputFocus::Pagination
    );
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(app.sns_state.subscriptions.table.selected, 10);
    press(&mut app, KeyCode::Char('3'), KeyModifiers::NONE);
    open(&mut app);
    assert_eq!(app.sns_state.subscriptions.table.selected, 20);
    assert_eq!(app.sns_state.topics.selected, 0);
    assert_eq!(app.sns_state.topics.filter, "CHOSEN");
    press(&mut app, KeyCode::Char('p'), KeyModifiers::NONE);
    assert_eq!(app.mode, Mode::ColumnSelector);
    assert_eq!(
        prefs(&app)
            .columns()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Protocol",
            "Endpoint",
            "Subscription ARN",
            "Status",
            "Owner"
        ]
    );
    let index = prefs(&app)
        .rows()
        .iter()
        .position(|r| matches!(r,PreferenceRow::Column(c) if c.id==Column::Endpoint.id()))
        .unwrap();
    app.column_selector_index = index;
    app.handle_action(Action::ToggleColumn);
    assert!(!app
        .sns_state
        .subscriptions
        .visible_column_ids
        .contains(&Column::Endpoint.id()));
    app.sns_state.subscriptions.visible_column_ids = vec![Column::Protocol.id()];
    let index = prefs(&app)
        .rows()
        .iter()
        .position(|r| matches!(r,PreferenceRow::Column(c) if c.id==Column::Protocol.id()))
        .unwrap();
    app.column_selector_index = index;
    app.handle_action(Action::ToggleColumn);
    assert_eq!(
        app.sns_state.subscriptions.visible_column_ids,
        [Column::Protocol.id()]
    );
    let index = prefs(&app)
        .rows()
        .iter()
        .position(|r| {
            matches!(
                r,
                PreferenceRow::PageSize {
                    value: PageSize::TwentyFive,
                    ..
                }
            )
        })
        .unwrap();
    app.column_selector_index = index;
    app.handle_action(Action::ToggleColumn);
    assert_eq!(
        app.sns_state.subscriptions.table.page_size,
        PageSize::TwentyFive
    );
    assert_eq!(app.sns_state.subscriptions.table.selected, 0);
    assert_eq!(app.sns_state.topics.page_size, PageSize::Fifty);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert_eq!(
        app.sns_state.subscriptions.visible_column_ids,
        [Column::Protocol.id()]
    );
    assert!(!app.sns_state.topics.loading);
}
#[test]
fn selected_subscription_copy_and_console_follow_filtered_row_and_pending_never_copies_fake_arn() {
    let mut app = loaded();
    app.sns_state.subscriptions.table.filter = "user024".into();
    let arn = row(24).subscription_arn;
    let buffer = Buffer::empty(Rect::new(0, 0, 1, 1));
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(app.clipboard.complete_with(&buffer, |s| {
        assert_eq!(s, arn);
        Ok(())
    }));
    assert!(app
        .get_console_url()
        .ends_with(&format!("#/subscription/{}", urlencoding::encode(&arn))));
    app.sns_state.subscriptions.table.items = vec![SnsSubscription {
        subscription_arn: "PendingConfirmation".into(),
        status: "Pending confirmation".into(),
        ..row(24)
    }]
    .into();
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(app.clipboard.notice().unwrap().failed);
    assert!(!app
        .clipboard
        .complete_with(&buffer, |_| panic!("pending ARN must not be copied")));
    assert!(app
        .get_console_url()
        .ends_with(&format!("#/topic/{}", urlencoding::encode(TOPIC))));
}
#[test]
fn cli_copy_and_output_use_topic_scoped_subscription_read_even_for_pending_rows() {
    let mut app = loaded();
    app.sns_state.subscriptions.table.items = vec![SnsSubscription {
        subscription_arn: "PendingConfirmation".into(),
        status: "Pending confirmation".into(),
        ..row(0)
    }]
    .into();
    let invocation = crate::cli_command::invocation(&app).unwrap();
    assert_eq!(
        &invocation.args[..2],
        ["sns", "list-subscriptions-by-topic"]
    );
    assert!(invocation.display.contains(TOPIC));
    assert!(!invocation.display.contains("PendingConfirmation"));
    press(&mut app, KeyCode::Char('y'), KeyModifiers::CONTROL);
    app.clipboard
        .complete_with(&Buffer::empty(Rect::new(0, 0, 1, 1)), |text| {
            assert_eq!(text, invocation.display);
            Ok(())
        });
    press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(app.clipboard.snapshot_requested());
}
#[tokio::test]
async fn empty_success_and_denied_reads_are_distinct_and_refresh_clears_previous_rows() {
    let mut app = app();
    open(&mut app);
    // A denied read shows an explicit failure, never an empty "No subscriptions".
    finish(&mut app, Err("AuthorizationError: denied".into())).await;
    assert_eq!(
        app.sns_state.subscriptions.read_status(),
        crate::async_read::ReadStatus::Failed
    );
    let text = screen(&app, 240, 40);
    assert!(text.contains("Read failed") && text.contains("denied"));
    assert!(!text.contains("No subscriptions for this topic"));
    // A successful empty read is Ready, shown as the genuine empty state.
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    finish(&mut app, Ok(vec![])).await;
    assert!(app.sns_state.subscriptions.read_status().is_ready());
    assert!(screen(&app, 240, 40).contains("No subscriptions for this topic"));
    // Load one row, then refresh: the row is dropped the instant the refresh
    // begins and never reappears while loading.
    finish(&mut app, Ok(vec![row(0)])).await;
    assert_eq!(app.sns_state.subscriptions.table.items.len(), 1);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(app.sns_state.subscriptions.table.items.is_empty());
    let loading = screen(&app, 240, 40);
    assert!(loading.contains("Loading subscriptions"));
    assert!(!loading.contains("user000"));
    // A failed refresh leaves no rows and shows no stale data.
    finish(&mut app, Err("ExpiredToken: expired".into())).await;
    assert!(app.sns_state.subscriptions.table.items.is_empty());
    let failed = screen(&app, 240, 40);
    assert!(failed.contains("Read failed") && failed.contains("expired"));
    assert!(failed.contains("credentials expired") && failed.contains("Renew the credentials"));
    assert!(failed.contains("Ctrl+R: retry"));
    assert!(!app.sns_state.subscriptions.read.is_pending());
    assert!(!failed.contains("user000"));
    assert!(!failed.contains("previously loaded"));
}
#[tokio::test]
async fn escape_context_switch_and_service_change_abort_pending_task() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    for case in 0..6 {
        let mut app = app();
        open(&mut app);
        // A drop guard stands in for the spawned read: aborting the task (on
        // context change or close) drops the future and flips the flag, which
        // is the real cancellation signal — no network is ever opened.
        let aborted = Arc::new(AtomicBool::new(false));
        struct Guard(Arc<AtomicBool>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let guard = Guard(aborted.clone());
        let topic = app.sns_state.subscriptions.topic.as_ref().unwrap().clone();
        let scope = scope(&app, &topic);
        let state = &mut app.sns_state.subscriptions;
        state.read.request(scope);
        assert!(state.read.start(async move {
            let _guard = guard;
            std::future::pending::<Result<Vec<SnsSubscription>, String>>().await
        }));
        tokio::task::yield_now().await;
        match case {
            0 => app.aws.profile = "other".into(),
            1 => app.aws.config.region = "eu-west-1".into(),
            2 => app.aws.config.account_id = "other".into(),
            3 => app.aws.config.role_arn = "other".into(),
            4 => app.current_service = Service::S3Buckets,
            _ => press(&mut app, KeyCode::Esc, KeyModifiers::NONE),
        }
        if case < 5 {
            assert!(poll(&mut app).await);
        }
        tokio::task::yield_now().await;
        assert!(aborted.load(Ordering::SeqCst));
        assert!(!app.sns_state.subscriptions.busy());
        assert!(app.sns_state.subscriptions.topic.is_none());
    }
}
#[test]
fn columns_and_status_bar_are_complete_without_live_aws_data() {
    let mut app = loaded();
    let mut pending = row(1);
    pending.status = "Pending confirmation".into();
    pending.subscription_arn = "PendingConfirmation".into();
    app.sns_state.subscriptions.table.items = vec![row(0), pending].into();
    let text = screen(&app, 300, 40);
    for label in [
        "Protocol",
        "Endpoint",
        "Subscription ARN",
        "Status",
        "Pending confirmation",
        "Confirmed",
        "p preferences",
        "^p print",
        "^o console",
        "^r refresh",
        "^y copy CLI",
        "^e CLI output",
    ] {
        assert!(text.contains(label), "missing {label}");
    }
    for (w, h) in [(30, 8), (80, 18)] {
        screen(&app, w, h);
    }
    for col in Column::ALL {
        assert!(col.id().starts_with("column.sns.subscription."));
        assert_eq!(Column::from_id(col.id()), Some(col));
    }
}

#[test]
fn returning_from_subscriptions_restores_topics_list_console_link() {
    let mut app = loaded();
    assert!(app.get_console_url().contains("#/subscription/"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.sns_state.subscriptions.topic.is_none());
    // The topic remains selected, but the table must not inherit its deep link.
    assert_eq!(
        crate::sns::actions::selected_arn(&app).as_deref(),
        Some(TOPIC)
    );
    assert_eq!(
        app.get_console_url(),
        "https://us-east-1.console.aws.amazon.com/sns/v3/home?region=us-east-1#/topics"
    );
}

#[test]
fn refresh_cannot_rebind_old_subscriptions_to_a_changed_context() {
    let mut app = loaded();
    assert!(!app.sns_state.subscriptions.table.items.is_empty());
    app.aws.config.account_id = "999999999999".into();
    // Refresh may arrive before the next poll. It must discard the old view,
    // not bless cached rows under the newly selected AWS identity.
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(app.sns_state.subscriptions.topic.is_none());
    assert!(app.sns_state.subscriptions.table.items.is_empty());
    assert!(!app.sns_state.subscriptions.busy());
}

// ── The tabs of the topic page ────────────────────────────────────────────────

const POLICY: &str = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\",\n      \"Action\": \"sns:Publish\"\n    }\n  ]\n}";

/// What the topic read returns: its tags could not be read.
fn detail() -> TopicDetail {
    TopicDetail {
        attributes: Ok(TopicAttributes {
            display_name: "Alarms to Slack".into(),
            owner: "123456789012".into(),
            policy: POLICY.into(),
            kms_key: "alias/aws/sns".into(),
            content_based_deduplication: None,
            delivery_policy: "{\n  \"http\": {\n    \"defaultHealthyRetryPolicy\": {}\n  }\n}"
                .into(),
            delivery_logging: vec![DeliveryLogging {
                protocol: "AWS Lambda",
                success_role: "arn:aws:iam::123456789012:role/ok".into(),
                success_sample_rate: "25".into(),
                failure_role: String::new(),
            }],
        }),
        tags: Err("AuthorizationError: not authorized to perform SNS:ListTagsForResource".into()),
        data_protection: Err(
            "AuthorizationError: not authorized to perform SNS:GetDataProtectionPolicy".into(),
        ),
    }
}

/// Finish the topic read with `result`; the subscriptions read runs on and
/// never ends, so no request leaves the test.
async fn finish_detail(app: &mut App, result: Result<TopicDetail, String>) {
    let topic = app.sns_state.subscriptions.topic.as_ref().unwrap().clone();
    let detail = detail_scope(app, &topic);
    let state = &mut app.sns_state.subscriptions;
    if state.read.is_pending() {
        assert!(state.read.start(std::future::pending()));
    }
    let read = state.detail.as_mut().expect("entering reads the topic");
    let (started, _) = read
        .drive(&detail, "SNS topic read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(app).await);
}

fn tab(app: &mut App, to: Tab) {
    while app.sns_state.subscriptions.tab != to {
        press(app, KeyCode::Tab, KeyModifiers::NONE);
    }
}

#[test]
fn entering_a_topic_reads_its_tabs_and_shows_none_until_then() {
    let mut app = app();
    open(&mut app);
    assert!(matches!(
        app.sns_state.subscriptions.detail_status().0,
        crate::async_read::ReadStatus::Loading { .. }
    ));
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("Subscriptions ⋮ Access policy ⋮ Data protection policy ⋮ Delivery policy (HTTP/S) ⋮ Delivery status logging ⋮ Encryption ⋮ Tags"),
        "the console tabs, in console order: {text}"
    );
    assert!(text.contains("Display name: …") && text.contains("Topic owner: …"));

    tab(&mut app, Tab::AccessPolicy);
    let text = screen(&app, 240, 40);
    assert!(text.contains("Loading…"), "{text}");
    assert!(
        !text.contains("This topic has no access policy."),
        "never empty"
    );
    assert!(text.contains("Loading access policy"));
    tab(&mut app, Tab::Encryption);
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("Loading…") && !text.contains("Disabled"),
        "{text}"
    );
    tab(&mut app, Tab::Tags);
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("Tags (_)") && !text.contains("No tags."),
        "{text}"
    );
}

#[tokio::test]
async fn each_tab_shows_its_own_read_or_its_own_error() {
    let mut app = app();
    open(&mut app);
    finish_detail(&mut app, Ok(detail())).await;
    let text = screen(&app, 240, 40);
    assert!(text.contains("Display name: Alarms to Slack"), "{text}");
    assert!(text.contains("Topic owner: 123456789012"));
    assert!(
        text.contains("Loading subscriptions"),
        "Subscriptions still reads on its own"
    );

    tab(&mut app, Tab::AccessPolicy);
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("sns:Publish") && text.contains("2012-10-17"),
        "{text}"
    );
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(app.sns_state.subscriptions.policy_scroll, 1);
    // The shared viewer: a search Esc clears before Esc leaves the page.
    press(&mut app, KeyCode::Char('/'), KeyModifiers::NONE);
    assert_eq!(app.mode, Mode::ViewerSearch);
    for c in "Publish".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(screen(&app, 240, 40).contains("/Publish  1 of 1"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(
        app.sns_state.subscriptions.topic.is_some(),
        "the search goes first"
    );
    assert!(!screen(&app, 240, 40).contains("/Publish"));

    tab(&mut app, Tab::DataProtectionPolicy);
    let text = screen(&app, 240, 40);
    assert!(text.contains("SNS:GetDataProtectionPolicy"), "{text}");

    tab(&mut app, Tab::DeliveryPolicy);
    let text = screen(&app, 240, 40);
    assert!(text.contains("defaultHealthyRetryPolicy"), "{text}");

    tab(&mut app, Tab::DeliveryStatusLogging);
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("AWS Lambda success sample rate: 25%"),
        "{text}"
    );
    assert!(text.contains(
        "AWS Lambda IAM role for successful deliveries: arn:aws:iam::123456789012:role/ok"
    ));
    assert!(text.contains("AWS Lambda IAM role for failed deliveries: -"));

    tab(&mut app, Tab::Encryption);
    let text = screen(&app, 240, 40);
    assert!(text.contains("Encryption: Enabled"), "{text}");
    assert!(text.contains("AWS KMS key: alias/aws/sns"));

    // Tags: its own read failed, and only its table says so.
    tab(&mut app, Tab::Tags);
    let text = screen(&app, 240, 40);
    assert!(text.contains("SNS:ListTagsForResource"), "{text}");
    assert!(text.contains("Tags (_)"));
    assert!(
        text.contains("Display name: Alarms to Slack"),
        "the page stays"
    );

    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(app.sns_state.subscriptions.tab, Tab::Subscriptions, "wraps");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.sns_state.subscriptions.topic.is_none());
    assert!(
        app.sns_state.subscriptions.detail.is_none(),
        "leaving drops the read"
    );
}

#[tokio::test]
async fn a_failed_topic_read_says_so_and_an_unencrypted_topic_says_disabled() {
    let mut app = app();
    open(&mut app);
    finish_detail(
        &mut app,
        Err("AuthorizationError: not authorized to perform SNS:GetTopicAttributes".into()),
    )
    .await;
    let text = screen(&app, 240, 40);
    assert!(text.contains("Display name: unavailable"), "{text}");
    tab(&mut app, Tab::Encryption);
    assert!(screen(&app, 240, 40).contains("SNS:GetTopicAttributes"));

    let plain = TopicAttributes::default();
    assert_eq!(
        encryption_fields(&plain),
        [("Encryption", "Disabled".to_string())],
        "no key: disabled, and no key named"
    );
    let standard = SnsTopic::from_arn(TOPIC).unwrap();
    let ready = crate::async_read::ReadStatus::Ready { at: None };
    let names: Vec<_> = fields(&standard, ready, Some(&plain))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        ["Name", "ARN", "Type", "Display name", "Topic owner"]
    );
    let fifo = SnsTopic::from_arn("arn:aws:sns:us-east-1:123456789012:orders.fifo").unwrap();
    let dedup = TopicAttributes {
        content_based_deduplication: Some(false),
        ..Default::default()
    };
    assert_eq!(
        fields(&fifo, ready, Some(&dedup)).last().unwrap(),
        &(
            "Content-based message deduplication",
            "Disabled".to_string()
        )
    );
}

#[tokio::test]
async fn tags_tab_uses_the_shared_tags_input_sort_and_preferences() {
    let mut app = app();
    open(&mut app);
    finish_detail(
        &mut app,
        Ok(TopicDetail {
            tags: Ok(vec![
                ("team".into(), "ops".into()),
                ("app".into(), "web".into()),
            ]),
            ..detail()
        }),
    )
    .await;
    tab(&mut app, Tab::Tags);
    let keys = |app: &App| -> Vec<String> {
        let (sort, direction) = crate::tags::sort_of(app.sns_state.tags_sort);
        let state = &app.sns_state.subscriptions;
        crate::tags::filtered_in(&state.tags.items, &state.tags.filter, sort, direction)
            .iter()
            .map(|(key, _)| key.clone())
            .collect()
    };
    assert_eq!(keys(&app), ["app", "team"], "Key ascending");
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("Tags (2)") && text.contains("Key ↑"),
        "{text}"
    );
    crate::sort_tests::sort_by(&mut app, "Value");
    assert_eq!(keys(&app), ["team", "app"], "ops before web");

    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(app.sns_state.subscriptions.tags.selected, 1);
    assert_eq!(app.sns_state.subscriptions.table.selected, 0);
    press(&mut app, KeyCode::Char('i'), KeyModifiers::NONE);
    for c in "te".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(app.sns_state.subscriptions.tags.filter, "te");
    assert!(app.sns_state.subscriptions.table.filter.is_empty());
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.mode = Mode::Normal;

    press(&mut app, KeyCode::Char('p'), KeyModifiers::NONE);
    assert_eq!(app.mode, Mode::ColumnSelector);
    let model = prefs(&app);
    assert_eq!(
        model
            .columns()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>(),
        ["Key", "Value"]
    );
    assert_eq!(
        model
            .rows()
            .iter()
            .filter(|r| matches!(r, PreferenceRow::PageSize { .. }))
            .count(),
        3
    );
}

#[tokio::test]
async fn ctrl_y_ctrl_o_and_preferences_follow_the_tab_on_screen() {
    let mut app = loaded();
    let topic_url = format!("#/topic/{}", urlencoding::encode(TOPIC));
    assert!(app.get_console_url().contains("#/subscription/"));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(line(&app).starts_with("aws sns list-subscriptions-by-topic"));
    for (to, expected) in [
        (Tab::AccessPolicy, "aws sns get-topic-attributes"),
        (Tab::Encryption, "aws sns get-topic-attributes"),
        (Tab::Tags, "aws sns list-tags-for-resource"),
    ] {
        tab(&mut app, to);
        let command = line(&app);
        assert!(
            command.starts_with(expected) && command.contains(TOPIC),
            "{to:?}: {command}"
        );
        assert!(
            app.get_console_url().ends_with(&topic_url),
            "{to:?}: the topic, not a subscription"
        );
    }
    // A document and a pane have no preferences.
    for to in [Tab::AccessPolicy, Tab::Encryption] {
        tab(&mut app, to);
        press(&mut app, KeyCode::Char('p'), KeyModifiers::NONE);
        assert_eq!(app.mode, Mode::Normal, "{to:?}");
    }
}

#[tokio::test]
async fn ctrl_r_reads_both_again_and_nothing_older_shows() {
    let mut app = app();
    open(&mut app);
    finish_detail(
        &mut app,
        Ok(TopicDetail {
            tags: Ok(vec![("team".into(), "ops".into())]),
            ..detail()
        }),
    )
    .await;
    assert_eq!(app.sns_state.subscriptions.tags.items.len(), 1);
    tab(&mut app, Tab::AccessPolicy);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    let state = &app.sns_state.subscriptions;
    assert!(state.tags.items.is_empty(), "nothing older shows");
    assert_eq!(state.policy_scroll, 0);
    assert!(matches!(
        state.detail_status().0,
        crate::async_read::ReadStatus::Loading { .. }
    ));
    let text = screen(&app, 240, 40);
    assert!(
        text.contains("Loading…") && !text.contains("sns:Publish"),
        "{text}"
    );
}
