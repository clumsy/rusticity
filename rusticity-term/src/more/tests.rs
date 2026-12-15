use super::*;
use crate::spec_table::{AnyTable, Spec};

struct Row(u32);

const SPEC: Spec<Row> = &[("Number", |r| r.0.to_string())];

fn scope() -> ReadScope {
    let app = App::new_without_client("default".to_string(), None);
    ReadScope::from_app(&app, "test:history")
}

fn table(token: Option<&str>) -> Table<Row> {
    let mut table = Table::new(SPEC);
    table.rows.items = vec![Row(1), Row(2)].into();
    table.rows.next_token = token.map(str::to_string);
    table
}

async fn settle<T: Send + 'static, F, Fut>(
    more: &mut More<T>,
    table: &mut Table<T>,
    scope: &ReadScope,
    fetch: F,
) -> (bool, Option<String>)
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Page<T>, String>> + Send + 'static,
{
    let (started, _) = more.poll(table, scope, "Test", fetch).await;
    assert!(started, "the queued read starts");
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    more.poll(table, scope, "Test", |_| async { unreachable!() })
        .await
}

#[tokio::test]
async fn a_page_is_appended_and_its_token_replaces_the_old_one() {
    let (mut more, scope) = (More::default(), scope());
    let mut table = table(Some("t1"));
    assert!(more.request(&table, scope.clone()));
    assert!(more.is_busy(), "no second read while one runs");
    assert!(!more.request(&table, scope.clone()));
    let fetch = |token: String| async move {
        assert_eq!(token, "t1");
        Ok((vec![Row(3)], Some("t2".to_string())))
    };
    let (changed, error) = settle(&mut more, &mut table, &scope, fetch).await;
    assert!(changed && error.is_none());
    assert_eq!(table.rows.items.len(), 3);
    assert_eq!(table.rows.next_token.as_deref(), Some("t2"));
    assert!(table.more());
}

#[tokio::test]
async fn the_last_page_clears_the_token() {
    let (mut more, scope) = (More::default(), scope());
    let mut table = table(Some("t1"));
    more.request(&table, scope.clone());
    let fetch = |_| async { Ok((vec![Row(3)], None)) };
    settle(&mut more, &mut table, &scope, fetch).await;
    assert!(!table.more());
    assert!(!more.request(&table, scope), "nothing left to read");
}

#[tokio::test]
async fn a_failed_page_keeps_the_rows_and_the_token_for_another_try() {
    let (mut more, scope) = (More::default(), scope());
    let mut table = table(Some("t1"));
    more.request(&table, scope.clone());
    let fetch = |_| async { Err::<Page<Row>, _>("CodeBuild ListBuildsForProject: denied".into()) };
    let (_, error) = settle(&mut more, &mut table, &scope, fetch).await;
    assert_eq!(
        error.as_deref(),
        Some("CodeBuild ListBuildsForProject: denied")
    );
    assert_eq!(table.rows.items.len(), 2);
    assert_eq!(table.rows.next_token.as_deref(), Some("t1"));
    assert!(more.request(&table, scope), "m tries again");
}

#[tokio::test]
async fn a_cancelled_read_appends_nothing() {
    let (mut more, scope) = (More::default(), scope());
    let mut table = table(Some("t1"));
    more.request(&table, scope.clone());
    more.cancel();
    assert!(!more.is_busy());
    let (changed, error) = more
        .poll(&mut table, &scope, "Test", |_| async { unreachable!() })
        .await;
    assert!(!changed && error.is_none());
    assert_eq!(table.rows.items.len(), 2);
}

#[tokio::test]
async fn a_read_of_another_context_is_dropped() {
    let (mut more, scope) = (More::default(), scope());
    let mut table = table(Some("t1"));
    more.request(&table, scope.clone());
    let other = ReadScope::from_app(
        &App::new_without_client("other".to_string(), None),
        "test:elsewhere",
    );
    let (changed, _) = more
        .poll(&mut table, &other, "Test", |_| async { unreachable!() })
        .await;
    assert!(!changed);
    assert_eq!(table.rows.items.len(), 2);
}
