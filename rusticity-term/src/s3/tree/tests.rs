use super::*;
use crate::app::Tab;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Listing, String>>;

fn bucket(name: &str, region: &str) -> crate::s3::Bucket {
    crate::s3::Bucket {
        name: name.into(),
        region: region.into(),
        creation_date: String::new(),
    }
}

fn listing(keys: &[&str]) -> Listing {
    Listing {
        region: "eu-west-1".into(),
        objects: keys
            .iter()
            .map(|key| Object {
                key: key.to_string(),
                size: 1,
                last_modified: String::new(),
                is_prefix: key.ends_with('/'),
                storage_class: "STANDARD".into(),
            })
            .collect(),
    }
}

fn push_tab(app: &mut App, service: Service) -> TabId {
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service,
        title: "S3 › Buckets".into(),
        breadcrumb: "S3 › Buckets".into(),
    });
    app.current_tab = app.tabs.len() - 1;
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(app);
    id
}

/// One S3 tab on the bucket list with `b0` and `b1`. Boxed: the app is
/// large, and these test futures hold it across every poll.
fn app() -> Box<App> {
    let mut app = Box::new(App::new_without_client(
        "test".into(),
        Some("us-east-1".into()),
    ));
    push_tab(&mut app, Service::S3Buckets);
    app.s3_state.buckets.items = vec![bucket("b0", "eu-west-1"), bucket("b1", "eu-west-1")].into();
    app.s3_state.bucket_visible_rows.set(20);
    crate::s3::inventory::mark_loaded(&mut app);
    app
}

/// Queue the wanted reads and start `node` with a local reply instead of S3.
fn start(app: &mut App, node: &Node) -> Reply {
    queue_wanted(app);
    let (tx, rx) = oneshot::channel();
    let read = app.s3_state.tree.0.get_mut(node).expect("queued");
    assert!(read.start(async move { rx.await.unwrap() }));
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    Box::pin(tab_runtime::poll(app)).await
}

fn screen(app: &App) -> Vec<String> {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .chunks(160)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect()
}

/// The screen rows from the one that shows `first`.
fn rows_from(app: &App, first: &str) -> Vec<String> {
    let rows = screen(app);
    let at = rows
        .iter()
        .position(|row| row.contains(first))
        .unwrap_or_else(|| panic!("no {first:?} in\n{}", rows.join("\n")));
    rows[at..].to_vec()
}

fn bucket_node(name: &str) -> Node {
    Node::Bucket(name.into())
}

fn objects_node(bucket: &str, prefix: &str) -> Node {
    Node::Objects {
        bucket: bucket.into(),
        prefix: prefix.into(),
    }
}

fn loading(app: &App) -> bool {
    matches!(app.s3_state.load_status(), ReadStatus::Loading { .. })
}

#[tokio::test]
async fn an_expanded_bucket_lists_in_the_background_while_the_cursor_moves() {
    let mut app = app();
    app.handle_action(Action::ExpandRow);
    let tx = start(&mut app, &bucket_node("b0"));
    let rows = rows_from(&app, "🪣  b0");
    assert!(rows[0].contains("▼"), "{rows:#?}");
    assert!(rows[1].contains("Loading…"), "{rows:#?}");
    assert!(rows[2].contains("🪣  b1"), "{rows:#?}");
    assert!(loading(&app));

    // The loading row takes no selection: the cursor moves on to b1.
    app.handle_action(Action::NextItem);
    assert_eq!(app.s3_state.selected_row, 1);

    tx.send(Ok(listing(&["logs/", "a.txt"]))).unwrap();
    assert!(settle(&mut app).await);
    let rows = rows_from(&app, "🪣  b0");
    assert!(rows[1].contains("logs/") && rows[2].contains("a.txt"));
    assert!(!rows.iter().any(|row| row.contains("Loading…")));
    // The cursor stays on b1, now below the new rows.
    assert_eq!(app.s3_state.selected_row, 3);
    assert!(app.s3_state.load_status().is_ready());
}

#[tokio::test]
async fn a_folder_lists_under_its_row_and_a_failure_shows_there() {
    let mut app = app();
    app.s3_state.expanded_prefixes.insert("b0".into());
    app.s3_state
        .bucket_preview
        .insert("b0".into(), listing(&["logs/", "tmp/"]).objects);
    app.s3_state.expanded_prefixes.insert("logs/".into());
    app.s3_state.expanded_prefixes.insert("tmp/".into());
    app.s3_state.sync_pending = true;
    let logs = start(
        &mut app,
        &Node::Folder {
            bucket: "b0".into(),
            prefix: "logs/".into(),
        },
    );
    let (tmp_tx, tmp_rx) = oneshot::channel::<Result<Listing, String>>();
    let tmp = Node::Folder {
        bucket: "b0".into(),
        prefix: "tmp/".into(),
    };
    assert!(app
        .s3_state
        .tree
        .0
        .get_mut(&tmp)
        .unwrap()
        .start(async move { tmp_rx.await.unwrap() }));
    let rows = rows_from(&app, "🪣  b0");
    assert!(rows[1].contains("logs/") && rows[2].contains("Loading…"));
    assert!(rows[3].contains("tmp/") && rows[4].contains("Loading…"));

    logs.send(Ok(listing(&["logs/2024.txt"]))).unwrap();
    tmp_tx.send(Err("AccessDenied: no".into())).unwrap();
    settle(&mut app).await;
    let rows = rows_from(&app, "🪣  b0");
    assert!(rows[2].contains("2024.txt"), "{rows:#?}");
    assert!(rows[4].contains("AccessDenied: no"), "{rows:#?}");
    assert!(!rows.iter().any(|row| row.contains("Loading…")));
}

#[tokio::test]
async fn a_parked_tab_finishes_its_listing_and_focus_never_moves() {
    let mut app = app();
    let owner = app.tabs[0].id;
    app.handle_action(Action::ExpandRow);
    let tx = start(&mut app, &bucket_node("b0"));
    push_tab(&mut app, Service::S3Buckets);
    crate::s3::inventory::mark_loaded(&mut app);
    assert!(
        app.s3_state.bucket_preview.is_empty(),
        "the new tab is its own"
    );
    assert!(matches!(
        tab_runtime::status_for(&app, owner),
        ReadStatus::Loading { .. }
    ));
    assert!(tab_runtime::has_background_work(&app));

    tx.send(Ok(listing(&["a.txt"]))).unwrap();
    assert!(settle(&mut app).await);
    assert!(tab_runtime::status_for(&app, owner).is_ready());
    assert_eq!(app.current_tab, 1, "focus never moves");
    assert!(app.s3_state.bucket_preview.is_empty());

    app.handle_action(Action::PrevTab);
    tab_runtime::sync_active(&mut app);
    assert_eq!(app.s3_state.bucket_preview["b0"].len(), 1);
}

#[tokio::test]
async fn entering_a_bucket_clears_the_table_and_only_its_own_listing_lands() {
    let mut app = app();
    app.s3_state.objects = listing(&["stale.txt"]).objects;
    app.handle_action(Action::Select);
    assert_eq!(app.s3_state.current_bucket.as_deref(), Some("b0"));
    assert!(app.s3_state.objects.is_empty());
    assert!(loading(&app));
    let rows = screen(&app).join("\n");
    assert!(rows.contains("Loading…") && !rows.contains("stale.txt"));
    assert!(!rows.contains("Objects (0)"));

    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Ok(listing(&["logs/", "a.txt"]))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.s3_state.objects.len(), 2);
    assert!(app.s3_state.load_status().is_ready());
    assert!(screen(&app).join("\n").contains("Objects (2)"));

    // Into a folder, then back out before its listing lands: it never shows.
    app.handle_action(Action::Select);
    assert_eq!(app.s3_state.prefix_stack, ["logs/"]);
    assert!(app.s3_state.objects.is_empty());
    let tx = start(&mut app, &objects_node("b0", "logs/"));
    app.s3_state.prefix_stack.clear();
    tx.send(Ok(listing(&["logs/late.txt"]))).ok();
    queue_wanted(&mut app);
    assert!(!app
        .s3_state
        .tree
        .0
        .contains_key(&objects_node("b0", "logs/")));
    assert!(app.s3_state.objects.is_empty());

    // A result for the old AWS context is dropped too.
    let mut app = self::app();
    app.handle_action(Action::Select);
    let tx = start(&mut app, &objects_node("b0", ""));
    app.aws.config.region = "eu-west-1".into();
    tx.send(Ok(listing(&["a.txt"]))).ok();
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(&mut app).await;
    assert!(app.s3_state.objects.is_empty());
}

#[tokio::test]
async fn the_objects_table_has_its_own_read_time_and_the_bucket_list_keeps_its_own() {
    let mut app = app();
    let list_at = app.s3_state.list_status().read_at().unwrap();
    app.handle_action(Action::Select);
    assert_eq!(app.s3_state.load_status().read_at(), None, "not read yet");
    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Ok(listing(&["a.txt"]))).unwrap();
    assert!(settle(&mut app).await);
    let objects_at = app.s3_state.load_status().read_at().unwrap();
    assert!(objects_at > list_at, "the listing, not the bucket list");

    app.handle_action(Action::GoBack);
    assert!(app.s3_state.current_bucket.is_none());
    assert_eq!(app.s3_state.load_status().read_at(), Some(list_at));
}

#[test]
fn refreshing_the_bucket_list_keeps_its_columns_and_title_in_place() {
    let mut app = app();
    app.s3_state.buckets.items =
        vec![bucket("a-bucket-with-a-rather-long-name", "eu-west-1")].into();
    crate::s3::inventory::mark_loaded(&mut app);
    let headers = |app: &App| {
        let rows = screen(app);
        let at = rows.iter().rposition(|row| row.contains("╭─")).unwrap();
        (rows[at].clone(), rows[at + 1].clone())
    };
    let (title, before) = headers(&app);
    assert!(title.contains("General purpose buckets (1)"), "{title}");
    app.handle_action(Action::Refresh);
    assert!(loading(&app));
    let (title, during) = headers(&app);
    assert!(title.contains("General purpose buckets (_)"), "{title}");
    assert_eq!(during, before, "the columns keep their widths");
}

#[tokio::test]
async fn esc_cancels_a_running_listing_and_ctrl_r_reads_it_again() {
    let mut app = app();
    app.handle_action(Action::Select);
    let _tx = start(&mut app, &objects_node("b0", ""));
    app.handle_action(Action::GoBack);
    assert_eq!(app.s3_state.current_bucket.as_deref(), Some("b0"));
    assert_eq!(app.s3_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).join("\n").contains("Cancelled"));

    app.handle_action(Action::Refresh);
    assert!(loading(&app));
    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Err("AccessDenied: list".into())).unwrap();
    settle(&mut app).await;
    assert_eq!(app.s3_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).join("\n").contains("AccessDenied: list"));

    app.handle_action(Action::Refresh);
    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Ok(listing(&["a.txt"]))).unwrap();
    settle(&mut app).await;
    assert_eq!(app.s3_state.objects.len(), 1);

    // With no read running, Esc leaves the bucket.
    app.handle_action(Action::GoBack);
    assert_eq!(app.s3_state.current_bucket, None);
}

#[tokio::test]
async fn a_bucket_with_no_region_keeps_the_region_its_listing_found() {
    let mut app = app();
    app.s3_state.buckets.items[0].region.clear();
    app.handle_action(Action::ExpandRow);
    let tx = start(&mut app, &bucket_node("b0"));
    tx.send(Ok(listing(&["a.txt"]))).unwrap();
    settle(&mut app).await;
    assert_eq!(app.s3_state.buckets.items[0].region, "eu-west-1");
}

#[tokio::test]
async fn a_folder_in_the_objects_table_loads_under_its_row() {
    let mut app = app();
    app.handle_action(Action::Select);
    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Ok(listing(&["logs/", "a.txt"]))).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::ExpandRow);
    assert!(app.s3_state.expanded_prefixes.contains("logs/"));
    let folder = Node::Folder {
        bucket: "b0".into(),
        prefix: "logs/".into(),
    };
    assert_eq!(app.s3_state.selected_object, 0, "stays until rows show");
    let tx = start(&mut app, &folder);
    let rows = rows_from(&app, "📁  logs/");
    assert!(rows[1].contains("╰─ Loading…"), "{rows:#?}");
    assert!(rows[2].contains("a.txt"), "{rows:#?}");
    assert!(screen(&app).join("\n").contains("Objects (2)"));
    app.handle_action(Action::NextItem);
    assert_eq!(app.s3_state.selected_object, 1);

    tx.send(Ok(listing(&["logs/x.txt"]))).unwrap();
    settle(&mut app).await;
    let rows = rows_from(&app, "📁  logs/");
    assert!(rows[1].contains("x.txt") && rows[2].contains("a.txt"));
    // The cursor stays on a.txt.
    assert_eq!(app.s3_state.selected_object, 2);

    // A cursor still on the opened folder lands on its first row.
    app.handle_action(Action::Refresh);
    let tx = start(&mut app, &objects_node("b0", ""));
    tx.send(Ok(listing(&["logs/", "a.txt"]))).unwrap();
    settle(&mut app).await;
    assert_eq!(app.s3_state.selected_object, 0);
    let tx = start(&mut app, &folder);
    tx.send(Ok(listing(&["logs/x.txt"]))).unwrap();
    settle(&mut app).await;
    assert_eq!(app.s3_state.selected_object, 1);
}
