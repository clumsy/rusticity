//! App-level tests for Bedrock › Foundation models. Reads are injected; no
//! test makes an AWS request.
use super::*;
use crate::keymap::handle_key;
use crate::preferences::bindings;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use std::time::Duration;

fn model(id: &str, name: &str, provider: &str) -> FoundationModel {
    FoundationModel {
        model_id: id.into(),
        model_name: name.into(),
        provider: provider.into(),
        input_modalities: vec!["TEXT".into(), "IMAGE".into()],
        output_modalities: vec!["TEXT".into()],
        streaming: Some(true),
        customizations: vec!["FINE_TUNING".into()],
        inference_types: vec!["ON_DEMAND".into(), "PROVISIONED".into()],
        lifecycle: "ACTIVE".into(),
        arn: format!("arn:aws:bedrock:us-east-1::foundation-model/{id}"),
        ..Default::default()
    }
}

fn detail() -> FoundationModelDetail {
    FoundationModelDetail {
        model: FoundationModel {
            streaming: Some(false),
            lifecycle: "LEGACY".into(),
            legacy_time: "2026-06-01 00:00:00 (UTC)".into(),
            start_of_life_time: "2025-01-01 00:00:00 (UTC)".into(),
            public_extended_access_time: "2026-09-01 00:00:00 (UTC)".into(),
            ..model("b.text-v1", "Text One", "Bee")
        },
        access: Ok(ModelAccess {
            authorization: "AUTHORIZED".into(),
            entitlement: "AVAILABLE".into(),
            region: "AVAILABLE".into(),
            agreement: "ERROR".into(),
            agreement_error: "Offer expired".into(),
        }),
        pricing: Ok(vec![
            rusticity_core::bedrock::ModelPrice {
                dimension: "input".into(),
                description: "Input tokens".into(),
                price: "0.80".into(),
                unit: "1M tokens".into(),
            },
            rusticity_core::bedrock::ModelPrice {
                dimension: "output".into(),
                description: String::new(),
                price: "4.00".into(),
                unit: "1M tokens".into(),
            },
        ]),
    }
}

/// The list with two models, the cursor on `Embed`, which sorts first.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::BedrockFoundationModels;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.bedrock_state.list.rows.items = vec![
        model("b.text-v1", "Text One", "Bee"),
        FoundationModel {
            output_modalities: vec!["EMBEDDING".into()],
            ..model("a.embed-v1", "Embed", "Ay")
        },
    ]
    .into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

/// Enter on `Text One`, then the page read returns `result`.
async fn entered(result: Result<FoundationModelDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = ReadScope::from_app(&app, "bedrock:foundation-model:b.text-v1");
    let view = app.bedrock_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Model read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[test]
fn the_list_follows_athena_in_the_picker() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Bedrock › Foundation models"),
        at("Batch › Job queues") + 1
    );
    assert_eq!(at("Batch › Job queues"), at("Athena › Workgroups") + 1);
    assert_eq!(
        Service::BedrockFoundationModels.name(),
        "Bedrock › Foundation models"
    );
}

#[test]
fn the_list_shows_models_by_name_with_readable_values() {
    let app = app();
    let model = bindings::model_for(&app, Service::BedrockFoundationModels);
    let ids: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(
        ids,
        COLUMNS
            .iter()
            .map(|(id, _)| id.to_string())
            .collect::<Vec<_>>()
    );
    let visible: Vec<_> = model
        .columns()
        .filter(|c| c.visible)
        .map(|c| c.id.to_string())
        .collect();
    assert_eq!(visible, VISIBLE);
    let text = screen(&app);
    assert!(text.contains("Foundation models (2)"), "{text}");
    assert!(text.contains("Model name ↑"));
    for cell in [
        "Embed",
        "a.embed-v1",
        "Ay",
        "Text, Image",
        "Embedding",
        "Active",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    assert!(
        !text.contains("TEXT") && !text.contains("ACTIVE"),
        "no raw API names"
    );
    let names: Vec<_> = app
        .bedrock_state
        .list
        .filtered()
        .iter()
        .map(|m| m.model_name.clone())
        .collect();
    assert_eq!(names, ["Embed", "Text One"]);
}

#[test]
fn right_expands_a_row_and_enter_opens_the_model() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.bedrock_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Inference type: On-demand, Provisioned throughput"));

    press(&mut app, KeyCode::Enter);
    let view = app.bedrock_state.view.as_ref().unwrap();
    assert_eq!(view.source.model_id, "a.embed-v1");
    assert!(matches!(
        app.bedrock_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        breadcrumb(&app),
        ["Bedrock", "Foundation models", "a.embed-v1"]
    );
    let text = screen(&app);
    assert!(text.contains("Model ID: a.embed-v1"), "{text}");
    assert!(
        text.contains("Model name: …"),
        "the row is not the fresh read"
    );
    assert!(text.contains("Authorization: …") && text.contains("Loading…"));
}

#[tokio::test]
async fn the_page_shows_the_fresh_model_and_its_access() {
    let app = entered(Ok(detail())).await;
    let text = screen(&app);
    for field in [
        "Model name: Text One",
        "Sold by: Bee",
        "Inference type: On-demand, Provisioned throughput",
        "Input tokens: 0.80 per 1M tokens",
        "output: 4.00 per 1M tokens",
        "Streaming: No",
        "Lifecycle status: Legacy",
        "Legacy date: 2026-06-01 00:00:00 (UTC)",
        "Start of life: 2025-01-01 00:00:00 (UTC)",
        "Public extended access date: 2026-09-01 00:00:00 (UTC)",
        "Authorization: Authorized",
        "Entitlement: Available",
        "Region availability: Available",
        "Agreement: Error: Offer expired",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(!text.contains("Loading…"));
}

#[tokio::test]
async fn a_denied_access_read_marks_only_the_access_pane() {
    let error = "AccessDeniedException: bedrock:GetFoundationModelAvailability";
    let app = entered(Ok(FoundationModelDetail {
        access: Err(error.into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(
        text.contains("Model name: Text One"),
        "the model still shows"
    );
    assert!(text.contains("Authorization: unavailable"));
    assert!(
        text.contains("bedrock:GetFoundationModelAvailability"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_values() {
    let app = entered(Err(
        "AccessDeniedException: bedrock:GetFoundationModel".into()
    ))
    .await;
    let text = screen(&app);
    assert!(text.contains("bedrock:GetFoundationModel"));
    assert!(text.contains("Model name: unavailable"));
    assert!(text.contains("Authorization: unavailable"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    let text = screen(&app);
    assert!(text.contains("Model name: …"), "{text}");
    assert!(
        !text.contains("Authorized"),
        "nothing older while it reloads"
    );

    press(&mut app, KeyCode::Esc);
    assert!(app.bedrock_state.view.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.bedrock_state.view.is_none());
    assert_eq!(app.bedrock_state.list.rows.items.len(), 2);
}

#[tokio::test]
async fn the_page_takes_no_table_keys() {
    let mut app = entered(Ok(detail())).await;
    for key in [
        KeyCode::Char('i'),
        KeyCode::Char('p'),
        KeyCode::Tab,
        KeyCode::Down,
    ] {
        press(&mut app, key);
        assert_eq!(app.mode, Mode::Normal, "{key:?}");
    }
    assert!(table(&app).is_none(), "no preferences on a page of panes");
    assert!(app.bedrock_state.view.is_some());
}

#[tokio::test]
async fn ctrl_y_y_and_ctrl_o_follow_the_level_on_screen() {
    let mut app = app();
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("bedrock list-foundation-models"), "{line}");
    assert!(console_url(&app).ends_with("/bedrock/home?region=us-east-1#/model-catalog"));
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:bedrock:us-east-1::foundation-model/a.embed-v1")
    );
    press(&mut app, KeyCode::Enter);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("bedrock get-foundation-model") && line.contains("a.embed-v1"),
        "{line}"
    );
    assert!(console_url(&app).ends_with("#/model-catalog/serverless/a.embed-v1"));
}

#[tokio::test]
async fn an_aws_context_change_closes_the_model() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "us-west-2".into();
    assert!(poll(&mut app).await);
    assert!(app.bedrock_state.view.is_none());
}

#[test]
fn the_details_pane_follows_the_console_model_page() {
    let names: Vec<_> = fields(&model("m", "M", "P"), None, ReadStatus::UNTIMED)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names[..6],
        [
            "Model name",
            "Sold by",
            "Model ID",
            "Input modalities",
            "Output modalities",
            "Inference type",
        ],
        "the console fields first, in its order"
    );
    assert_eq!(
        inference_types(&["INFERENCE_PROFILE".into(), "ON_DEMAND".into()]),
        "Cross-region inference, On-demand"
    );
}

#[tokio::test]
async fn pricing_says_when_there_is_no_public_offer_or_it_cannot_be_read() {
    let app = entered(Ok(FoundationModelDetail {
        pricing: Ok(Vec::new()),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Public offer: None"));

    let error = "AccessDeniedException: bedrock:ListFoundationModelAgreementOffers";
    let app = entered(Ok(FoundationModelDetail {
        pricing: Err(error.into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("Public offer: unavailable"), "{text}");
    assert!(text.contains("bedrock:ListFoundationModelAgreementOffers"));
    assert!(
        text.contains("Authorization: Authorized"),
        "access still shows"
    );
}
