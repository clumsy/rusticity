//! Bedrock › Foundation models: the read-only model list of the Region, then
//! one model with its Details, Pricing and Access panes. Enter opens a
//! model; one read fills all three, see
//! `rusticity_core::bedrock::FoundationModelDetail`. The console model page
//! also shows a description, categories, release date, versions, context
//! size and languages; no public Bedrock API returns them, so they are not
//! shown.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context
//! and the model. Entering, refreshing or leaving a level clears it at
//! once; nothing older is shown during a reload or after a failed one. A
//! change of the AWS context closes the model.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, summary},
        DetailRead,
    },
    keymap::{Action, Mode},
    list_read::ListRead,
    spec_table::{AnyTable, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::bedrock::{
    BedrockClient, FoundationModel, FoundationModelDetail, ModelAccess, ModelPrice,
};

/// `ON_DEMAND` -> `On demand`, `TEXT` -> `Text`.
fn label(raw: &str) -> String {
    crate::ui::words::sentence(raw)
}

fn labels(raw: &[String]) -> String {
    raw.iter().map(|r| label(r)).collect::<Vec<_>>().join(", ")
}

/// The inference types as the console model page names them.
fn inference_types(raw: &[String]) -> String {
    raw.iter()
        .map(|r| match r.as_str() {
            "ON_DEMAND" => "On-demand".to_string(),
            "PROVISIONED" => "Provisioned throughput".to_string(),
            "INFERENCE_PROFILE" => "Cross-region inference".to_string(),
            other => label(other),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The list columns. Model name, ID and provider first, as the catalog
/// shows each model; the rest from the same read.
pub(crate) const COLUMNS: Spec<FoundationModel> = &[
    ("Model name", |m| m.model_name.clone()),
    ("Model ID", |m| m.model_id.clone()),
    ("Provider", |m| m.provider.clone()),
    ("Input modalities", |m| labels(&m.input_modalities)),
    ("Output modalities", |m| labels(&m.output_modalities)),
    ("Streaming", |m| crate::ui::flag::yes_no(m.streaming)),
    ("Inference type", |m| inference_types(&m.inference_types)),
    ("Customizations", |m| labels(&m.customizations)),
    ("Lifecycle status", |m| label(&m.lifecycle)),
    ("Legacy date", |m| m.legacy_time.clone()),
    ("End of life", |m| m.end_of_life_time.clone()),
    ("Model ARN", |m| m.arn.clone()),
    ("Start of life", |m| m.start_of_life_time.clone()),
    ("Public extended access date", |m| {
        m.public_extended_access_time.clone()
    }),
];

/// Shown at first; the other columns are in preferences.
const VISIBLE: &[&str] = &[
    "Model name",
    "Model ID",
    "Provider",
    "Input modalities",
    "Output modalities",
    "Lifecycle status",
];

/// The entered model.
pub struct View {
    /// Identity snapshot of the entered row.
    pub source: FoundationModel,
    pub(crate) read: DetailRead<FoundationModelDetail>,
}

/// Embedded at `app.bedrock_state`.
pub struct State {
    pub(crate) list: Table<FoundationModel>,
    pub(crate) inventory: ListRead<FoundationModel>,
    pub view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            list: crate::vpc::list::table(COLUMNS, VISIBLE, "Model name"),
            inventory: ListRead::default(),
            view: None,
        }
    }
}

impl State {
    /// The status of the level on screen.
    pub(crate) fn load_status(&self) -> ReadStatus {
        match &self.view {
            Some(view) => view.read.status(),
            None => self.inventory.status(),
        }
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::BedrockFoundationModels
}

/// True on an entered model.
pub(crate) fn detail_active(app: &App) -> bool {
    active(app) && app.bedrock_state.view.is_some()
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:bedrock-foundation-models")
}

fn page_key(model_id: &str) -> String {
    format!("bedrock:foundation-model:{model_id}")
}

fn view_scope(app: &App) -> Option<ReadScope> {
    let view = app.bedrock_state.view.as_ref()?;
    Some(ReadScope::from_app(app, page_key(&view.source.model_id)))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.bedrock_state;
    state.view = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.bedrock_state.inventory.mark_loaded(scope);
}

fn open(app: &mut App) {
    let state = &app.bedrock_state;
    let rows = state.list.filtered();
    let Some(model) = state.list.rows.get_selected(&rows).map(|m| (*m).clone()) else {
        return;
    };
    if model.model_id.is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, page_key(&model.model_id));
    app.bedrock_state.view = Some(View {
        source: model,
        read: DetailRead::requested(scope),
    });
    app.update_current_tab_breadcrumb();
}

fn close(app: &mut App) {
    app.bedrock_state.view = None;
    app.update_current_tab_breadcrumb();
}

/// The ARN `y` copies: the entered model, else the selected row.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let state = &app.bedrock_state;
    match &state.view {
        Some(view) => Some(view.source.arn.clone()),
        None => state
            .list
            .filtered()
            .get(state.list.rows.selected)
            .map(|m| m.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

fn refresh(app: &mut App) {
    match view_scope(app) {
        None => request(app),
        Some(scope) => {
            let view = app.bedrock_state.view.as_mut().unwrap();
            if view.read.matches_scope(&scope) {
                view.read.request(scope);
            } else {
                close(app);
            }
        }
    }
}

/// Esc: cancel a running read, else go up one level.
fn back(app: &mut App) -> bool {
    let state = &mut app.bedrock_state;
    if let Some(view) = &mut state.view {
        if view.read.is_busy() {
            view.read.cancel();
        } else {
            close(app);
        }
        return true;
    }
    if state.inventory.is_busy() {
        state.inventory.cancel(&mut state.list.rows);
        return true;
    }
    false
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app)
        || !matches!(
            app.mode,
            Mode::Normal | Mode::FilterInput | Mode::ErrorModal
        )
    {
        return false;
    }
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh(app);
                return true;
            }
            Action::GoBack => return back(app),
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    if let Some(view) = &app.bedrock_state.view {
        // The model page holds no table: `y` and the keys above, nothing
        // else (no filter, no preferences).
        if app.mode == Mode::Normal && *action == Action::Yank {
            let arn = view.source.arn.clone();
            app.clipboard.request_text(&arn);
        }
        return true;
    }
    if app.mode == Mode::Normal && *action == Action::Select {
        open(app);
        return true;
    }
    if *action == Action::OpenColumnSelector {
        return false;
    }
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, bedrock_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let read = BedrockClient::new(app.aws.config.clone());
    let state = &mut app.bedrock_state;
    let changed = crate::vpc::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Foundation models read",
        async move { read.list_foundation_models().await },
    )
    .await;
    let Some(scope) = view_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = app.bedrock_state.view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close(app);
        return true;
    }
    let id = view.source.model_id.clone();
    let (moved, _) = view
        .read
        .drive(&scope, "Model read failed", || async move {
            BedrockClient::new(config)
                .foundation_model_details(&id)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = vec!["Bedrock".to_string(), "Foundation models".to_string()];
    if let Some(view) = &app.bedrock_state.view {
        parts.push(view.source.model_id.clone());
    }
    parts
}

/// The console model catalog, or the page of the entered model.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    let route = match &app.bedrock_state.view {
        Some(view) => format!(
            "/model-catalog/serverless/{}",
            component(&view.source.model_id)
        ),
        None => "/model-catalog".to_string(),
    };
    ConsoleUrl::regional(region, "/bedrock/home")
        .query("region", region)
        .fragment(route)
        .finish()
}

/// The list, for preferences and sort; the model page has no table.
pub(crate) fn table(app: &App) -> Option<&dyn AnyTable> {
    let state = &app.bedrock_state;
    state.view.is_none().then_some(&state.list as &dyn AnyTable)
}

pub(crate) fn table_mut(app: &mut App) -> Option<&mut dyn AnyTable> {
    let state = &mut app.bedrock_state;
    if state.view.is_some() {
        return None;
    }
    Some(&mut state.list)
}

/// The Details pane. The fields the console model page shows come first, in
/// its order (`Provider` is its `Sold by`), then the ones only the API
/// returns. The model ID comes from the entered row, every other field only
/// from the fresh read.
pub(crate) fn fields(
    source: &FoundationModel,
    detail: Option<&FoundationModelDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f =
        |read: fn(&FoundationModel) -> String| fresh(status, detail, |d| value(&read(&d.model)));
    vec![
        ("Model name", f(|m| m.model_name.clone())),
        ("Sold by", f(|m| m.provider.clone())),
        ("Model ID", value(&source.model_id)),
        ("Input modalities", f(|m| labels(&m.input_modalities))),
        ("Output modalities", f(|m| labels(&m.output_modalities))),
        ("Inference type", f(|m| inference_types(&m.inference_types))),
        ("Streaming", f(|m| crate::ui::flag::yes_no(m.streaming))),
        ("Customizations", f(|m| labels(&m.customizations))),
        ("Lifecycle status", f(|m| label(&m.lifecycle))),
        ("Start of life", f(|m| m.start_of_life_time.clone())),
        ("Legacy date", f(|m| m.legacy_time.clone())),
        (
            "Public extended access date",
            f(|m| m.public_extended_access_time.clone()),
        ),
        ("End of life", f(|m| m.end_of_life_time.clone())),
        ("Model ARN", f(|m| m.arn.clone())),
    ]
}

/// `0.80 per 1M tokens`, as the offer rate card states it.
fn rate(r: &ModelPrice) -> String {
    match (r.price.as_str(), r.unit.as_str()) {
        ("", _) => String::new(),
        (price, "") => price.to_string(),
        (price, unit) => format!("{price} per {unit}"),
    }
}

/// The Pricing pane: each rate of the public offer, named by its
/// description, else its dimension. A model with no public offer says so.
pub(crate) fn pricing_fields(
    detail: Option<&FoundationModelDetail>,
    status: ReadStatus,
) -> Vec<(String, String)> {
    use crate::spec_table::value;
    match detail.map(|d| d.pricing.as_ref()) {
        Some(Ok(rates)) if rates.is_empty() => vec![("Public offer".into(), "None".into())],
        Some(Ok(rates)) => rates
            .iter()
            .map(|r| {
                let name = if r.description.is_empty() {
                    &r.dimension
                } else {
                    &r.description
                };
                (value(name), value(&rate(r)))
            })
            .collect(),
        Some(Err(_)) => vec![("Public offer".into(), "unavailable".into())],
        None => vec![(
            "Public offer".into(),
            fresh(status, None::<&ModelPrice>, |_| String::new()),
        )],
    }
}

/// `AUTHORIZED` -> `Authorized`; a failed agreement says why.
fn agreement(a: &ModelAccess) -> String {
    match (a.agreement.as_str(), a.agreement_error.as_str()) {
        ("ERROR", why) if !why.is_empty() => format!("Error: {why}"),
        (status, _) => label(status),
    }
}

/// The Access pane, from the availability read only.
pub(crate) fn access_fields(
    detail: Option<&FoundationModelDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let access = detail.map(|d| d.access.as_ref());
    let f = |read: fn(&ModelAccess) -> String| match access {
        Some(Ok(a)) => value(&read(a)),
        Some(Err(_)) => "unavailable".into(),
        None => fresh(status, None::<&ModelAccess>, |_| String::new()),
    };
    vec![
        ("Authorization", f(|a| label(&a.authorization))),
        ("Entitlement", f(|a| label(&a.entitlement))),
        ("Region availability", f(|a| label(&a.region))),
        ("Agreement", f(agreement)),
    ]
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.bedrock_state;
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            Texts {
                title: "Foundation models",
                placeholder: "Filter foundation models",
                no_items: "No foundation models in this Region.",
            },
            state.inventory.status(),
            state.inventory.error(),
            crate::vpc::list::style,
            area,
        );
        return;
    };
    let status = view.read.status();
    let detail = view.read.detail();
    let mut rest = area;
    let mut pane = |title, fields: Vec<(String, String)>| {
        let used = summary(title, fields).render(frame, rest);
        rest = Rect {
            y: rest.y + used.height,
            height: rest.height.saturating_sub(used.height),
            ..rest
        };
    };
    let own = |fields: Vec<(&'static str, String)>| {
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect::<Vec<_>>()
    };
    pane("Details", own(fields(&view.source, detail, status)));
    pane("Pricing", pricing_fields(detail, status));
    pane("Access", own(access_fields(detail, status)));
    // Loading, or why the model, or a part of its page, could not be read.
    let failed: Vec<String> = detail
        .map(|d| {
            [
                ("Pricing", d.pricing.as_ref().err()),
                ("Access", d.access.as_ref().err()),
            ]
            .into_iter()
            .filter_map(|(part, error)| error.map(|e| format!("{part}: {e}")))
            .collect()
        })
        .unwrap_or_default();
    if status.is_ready() && !failed.is_empty() {
        crate::ui::loading::render(
            frame,
            rest,
            ReadStatus::Failed,
            "",
            Some(&failed.join("\n")),
        );
    } else {
        crate::ui::loading::render(frame, rest, status, "", view.read.error());
    }
}

#[cfg(test)]
mod tests;
