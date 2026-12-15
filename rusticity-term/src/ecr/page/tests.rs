use super::*;
use crate::{
    ecr::{image::Image, repo::Repository},
    keymap::handle_key,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.current_service = Service::EcrRepositories;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ecr_state.repositories.items = vec![Repository {
        name: "web".into(),
        arn: "arn:aws:ecr:us-east-1:123456789012:repository/web".into(),
        ..Default::default()
    }]
    .into();
    app.ecr_state.current_repository = Some("web".into());
    app.ecr_state.current_repository_uri =
        Some("123456789012.dkr.ecr.us-east-1.amazonaws.com/web".into());
    app.ecr_state.images.items = vec![Image {
        tag: "latest".into(),
        digest: "sha256:0".into(),
        ..Default::default()
    }]
    .into();
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|f| ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn row(pairs: &[(&str, &str)]) -> Row {
    Row(pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect())
}

/// The queued read of the open tab finishes with `result`.
async fn finish(app: &mut App, result: Result<Vec<Row>, String>) {
    let page = &mut app.ecr_state.page;
    assert!(page.pending.is_some(), "a read is queued for the tab");
    let tab = page.pending.take().unwrap();
    page.running = Some(Running {
        tab,
        task: tokio::spawn(async { result.map(Read::Rows) }),
    });
    tokio::task::yield_now().await;
    assert!(poll(app).await);
}

#[test]
fn a_private_repository_opens_on_its_images_with_the_tabs_above() {
    let app = app();
    let text = screen(&app);
    assert!(
        text.contains("Images ⋮ Details ⋮ Permissions ⋮ Lifecycle policy ⋮ Tags"),
        "{text}"
    );
    assert!(
        text.contains("latest") && text.contains("Images (1)"),
        "{text}"
    );
    assert_eq!(tab(&app), RepoTab::Images);
}

#[test]
fn a_public_repository_keeps_its_images_alone() {
    let mut app = app();
    app.ecr_state.tab = Tab::Public;
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.ecr_state.page.tab, RepoTab::Images);
    assert!(!screen(&app).contains("Lifecycle policy"));
}

#[tokio::test]
async fn each_tab_reads_once_when_opened_and_shows_its_rows() {
    let mut app = app();
    press(&mut app, KeyCode::Tab);
    assert_eq!(tab(&app), RepoTab::Details);
    assert!(screen(&app).contains("Loading…"));
    finish(
        &mut app,
        Ok(vec![
            row(&[("Field", "Registry ID"), ("Value", "123456789012")]),
            row(&[("Field", "Scan on push"), ("Value", "true")]),
        ]),
    )
    .await;
    let text = screen(&app);
    assert!(
        text.contains("Details (2)") && text.contains("Registry ID"),
        "{text}"
    );
    assert!(!text.contains("latest"), "not the images: {text}");
    // Enter expands a row; it never opens an image of the hidden list.
    press(&mut app, KeyCode::Enter);
    assert!(app.ecr_state.scan.view.is_none());
    assert_eq!(app.ecr_state.page.sections[1].table.expanded_item, Some(0));

    press(&mut app, KeyCode::Tab);
    finish(
        &mut app,
        Ok(vec![permission_row(&rusticity_core::policy::Statement {
            sid: "pull".into(),
            effect: "Allow".into(),
            principal: "AWS: arn:aws:iam::111111111111:root".into(),
            action: "ecr:BatchGetImage".into(),
            resource: String::new(),
            condition: r#"{"Bool":{"aws:SecureTransport":"true"}}"#.into(),
        })]),
    )
    .await;
    let text = screen(&app);
    assert!(
        text.contains("Permissions (1)")
            && text.contains("Sid")
            && text.contains("Actions")
            && text.contains("● Allow")
            && text.contains("ecr:BatchGetImage"),
        "{text}"
    );
    assert!(
        !text.contains("aws:SecureTransport"),
        "a hidden part: {text}"
    );
    press(&mut app, KeyCode::Enter);
    assert!(
        screen(&app).contains(r#"Condition: {"Bool":{"aws:SecureTransport":"true"}}"#),
        "an expanded row shows every part"
    );
    press(&mut app, KeyCode::Enter);

    // Back on a loaded tab starts no read.
    press(&mut app, KeyCode::BackTab);
    assert!(app.ecr_state.page.pending.is_none());
    assert!(screen(&app).contains("Registry ID"));
}

#[tokio::test]
async fn a_failed_tab_shows_its_error_and_leaves_the_others() {
    let mut app = app();
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    assert_eq!(tab(&app), RepoTab::Lifecycle);
    finish(
        &mut app,
        Err("ECR GetLifecyclePolicy: AccessDeniedException: not authorized".into()),
    )
    .await;
    let text = screen(&app);
    assert!(text.contains("AccessDeniedException"), "{text}");
    assert!(text.contains("Lifecycle policy (0)"), "{text}");
    // Ctrl+R reads the tab again.
    app.handle_action(crate::keymap::Action::Refresh);
    assert_eq!(app.ecr_state.page.pending, Some(RepoTab::Lifecycle));
    assert!(app.ecr_state.page.sections[3].error.is_none());
    // Esc goes back to the images, then leaves the repository.
    press(&mut app, KeyCode::Esc);
    assert_eq!(tab(&app), RepoTab::Images);
    press(&mut app, KeyCode::Esc);
    assert!(app.ecr_state.current_repository.is_none());
}

#[tokio::test]
async fn another_repository_starts_on_its_images() {
    let mut app = app();
    press(&mut app, KeyCode::Tab);
    finish(&mut app, Ok(vec![row(&[("Field", "URI"), ("Value", "x")])])).await;
    app.ecr_state.current_repository = Some("api".into());
    assert_eq!(
        tab(&app),
        RepoTab::Images,
        "the state is another repository's"
    );
    assert!(poll(&mut app).await);
    assert!(app.ecr_state.page.sections[1].table.items.is_empty());
}

#[tokio::test]
async fn the_command_follows_the_open_tab() {
    let mut app = app();
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(line(&app).starts_with("aws ecr describe-images "));
    let expected = [
        (
            "aws ecr describe-repositories ",
            r#""repositoryNames":["web"]"#,
        ),
        (
            "aws ecr get-repository-policy ",
            r#""repositoryName":"web""#,
        ),
        ("aws ecr get-lifecycle-policy ", r#""repositoryName":"web""#),
        (
            "aws ecr list-tags-for-resource ",
            r#""resourceArn":"arn:aws:ecr:us-east-1:123456789012:repository/web""#,
        ),
    ];
    for (start, input) in expected {
        press(&mut app, KeyCode::Tab);
        let text = line(&app);
        assert!(text.starts_with(start) && text.contains(input), "{text}");
    }
}

#[tokio::test]
async fn tags_show_on_the_shared_tags_table_and_filter() {
    let mut app = app();
    for _ in 0..4 {
        press(&mut app, KeyCode::Tab);
    }
    assert_eq!(tab(&app), RepoTab::Tags);
    let page = &mut app.ecr_state.page;
    let tab = page.pending.take().unwrap();
    let tags = vec![("app".into(), "site".into()), ("team".into(), "web".into())];
    page.running = Some(Running {
        tab,
        task: tokio::spawn(async { Ok(Read::Tags(tags)) }),
    });
    tokio::task::yield_now().await;
    assert!(poll(&mut app).await);
    let text = screen(&app);
    assert!(
        text.contains("Tags (2)") && text.contains("Key") && text.contains("site"),
        "{text}"
    );
    press(&mut app, KeyCode::Char('i'));
    assert_eq!(app.mode, Mode::FilterInput);
    for c in "team".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(app.ecr_state.page.tags.filtered_len(), 1);
    let text = screen(&app);
    assert!(text.contains("web") && !text.contains("site"), "{text}");
}
