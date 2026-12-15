//! The page of an entered execution: the Details pane from
//! `DescribeExecution`, and its Events, Input and Output tabs. One read
//! fills the page; the events fail on their own, see
//! `rusticity_core::ExecutionDetail`. An execution is never started,
//! stopped or redriven here.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    elb::{
        view::{frame_detail, fresh, tab_table},
        DetailRead,
    },
    keymap::{Action, Mode},
    spec_table::{value, Keys, Spec, Table, Texts},
    ui::{duration, number, palette::Palette, words},
};
use ratatui::{prelude::*, widgets::Paragraph};
use rusticity_core::{ExecutionDetail, ExecutionEvent, ExecutionMetadata, StepFunctionsClient};

/// A finished execution is green, a running one yellow, a failed one red.
const STATES: Palette = Palette {
    good: &["Succeeded"],
    busy: &["Running", "Pending redrive"],
    bad: &["Failed", "Timed out", "Aborted"],
};

/// The Events table, in the console's words.
pub(crate) const EVENT_COLUMNS: Spec<ExecutionEvent> = &[
    ("ID", |e| e.id.to_string()),
    ("Type", |e| e.kind.clone()),
    ("Step", |e| e.step.clone()),
    ("Resource", |e| e.resource.clone()),
    ("Started after", |e| duration::millis(e.elapsed_millis)),
    ("Timestamp", |e| e.timestamp.clone()),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Events,
    Input,
    Output,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Events, Self::Input, Self::Output];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Events", "Input", "Output"];
}

/// The entered execution: its row, its read and what the read filled.
pub struct View {
    /// Identity snapshot of the entered execution.
    pub source: ExecutionMetadata,
    pub(crate) read: DetailRead<ExecutionDetail>,
    pub tab: Tab,
    pub(crate) events: Table<ExecutionEvent>,
    pub(crate) input: String,
    pub(crate) output: String,
    pub(crate) input_scroll: usize,
    pub(crate) output_scroll: usize,
}

pub(crate) fn scope(app: &App, arn: &str) -> ReadScope {
    ReadScope::from_app(app, format!("stepfunctions:execution:{arn}"))
}

impl View {
    pub(crate) fn open(source: ExecutionMetadata, scope: ReadScope) -> Self {
        Self {
            source,
            read: DetailRead::requested(scope),
            tab: Tab::default(),
            events: Table::new(EVENT_COLUMNS)
                .sorting("ID", |e| format!("{:012}", e.id))
                .sorting("Started after", |e| number::sort_key(e.elapsed_millis)),
            input: String::new(),
            output: String::new(),
            input_scroll: 0,
            output_scroll: 0,
        }
    }

    fn clear(&mut self) {
        self.events.clear();
        self.input.clear();
        self.output.clear();
        self.input_scroll = 0;
        self.output_scroll = 0;
    }

    /// Fill the tabs from the read that arrived.
    fn fill(&mut self) {
        let Some(detail) = self.read.detail() else {
            return;
        };
        let input = rusticity_core::pretty_definition(&detail.input);
        let output = rusticity_core::pretty_definition(&detail.output);
        let events = detail.events.clone().unwrap_or_default();
        self.input = input;
        self.output = output;
        self.events.rows.items = events.into();
    }

    /// The table on screen, none on the Input and Output tabs.
    pub(crate) fn table(&self) -> Option<&Table<ExecutionEvent>> {
        (self.tab == Tab::Events).then_some(&self.events)
    }

    pub(crate) fn table_mut(&mut self) -> Option<&mut Table<ExecutionEvent>> {
        (self.tab == Tab::Events).then_some(&mut self.events)
    }
}

/// The entered execution, when its page is on screen.
fn view(app: &App) -> Option<&View> {
    if !app.service_selected || app.current_service != Service::StepFunctionsStateMachines {
        return None;
    }
    app.stepfunctions_state.executions.execution.as_ref()
}

/// The Input or Output on screen in the shared text viewer, once read.
pub(crate) fn viewer_text(app: &App) -> Option<&str> {
    let view = view(app)?;
    let text = match view.tab {
        Tab::Events => return None,
        Tab::Input => &view.input,
        Tab::Output => &view.output,
    };
    (view.read.status().is_ready() && !text.is_empty()).then_some(text.as_str())
}

/// The viewer's scroll of the tab on screen.
pub(crate) fn scroll_mut(app: &mut App) -> Option<&mut usize> {
    let view = app.stepfunctions_state.executions.execution.as_mut()?;
    match view.tab {
        Tab::Events => None,
        Tab::Input => Some(&mut view.input_scroll),
        Tab::Output => Some(&mut view.output_scroll),
    }
}

/// Which text the viewer shows, for its search identity.
pub(crate) fn viewer_identity(app: &App) -> String {
    view(app)
        .map(|view| format!("{}:{:?}", view.source.arn, view.tab))
        .unwrap_or_default()
}

/// The Details pane, in console order.
pub(crate) fn fields(
    source: &ExecutionMetadata,
    detail: Option<&ExecutionDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    let f = |read: fn(&ExecutionDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", value(&source.arn)),
        ("Status", f(|d| words::sentence(&d.status))),
        ("Start time", f(|d| d.start_date.clone())),
        ("End time", f(|d| d.stop_date.clone())),
        (
            "Duration",
            f(|d| duration::millis(d.duration_millis.map(|ms| ms.min(i64::MAX as u64) as i64))),
        ),
        ("State machine", value(&source.state_machine_arn)),
        ("Version", f(|d| d.version_arn.clone())),
        ("Alias", f(|d| d.alias_arn.clone())),
        ("Input size", f(|d| size(d.input_included, &d.input))),
        ("Output size", f(|d| size(d.output_included, &d.output))),
        ("Redrive count", f(|d| number::count(d.redrive_count))),
        ("Redrive status", f(|d| words::sentence(&d.redrive_status))),
        ("Last redrive time", f(|d| d.redrive_date.clone())),
        ("Map Run", f(|d| d.map_run_arn.clone())),
        ("Error", f(|d| d.error.clone())),
        ("Cause", f(|d| d.cause.clone())),
    ]
}

/// The size of what the service holds; none when it keeps no data.
fn size(included: Option<bool>, text: &str) -> String {
    number::unit(included.filter(|kept| *kept).map(|_| text.len()), "bytes")
}

fn color(_label: &str, text: &str) -> Option<Color> {
    STATES.color(text)
}

pub(crate) fn render(frame: &mut Frame, app: &App, area: Rect) {
    let Some(view) = view(app) else {
        return;
    };
    let status = view.read.status();
    let summary = crate::ui::field::summary(
        "Details",
        fields(&view.source, view.read.detail(), status),
        color,
    );
    let tabs: Vec<(&str, usize)> = Tab::NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| (*name, i))
        .collect();
    let body = frame_detail(frame, summary, &tabs, view.tab as usize, area);
    let error = view.read.error();
    let section = view
        .read
        .detail()
        .and_then(|d| d.events.as_ref().err().map(String::as_str));
    match view.tab {
        Tab::Events => {
            let texts = Texts {
                title: "Events",
                placeholder: "Filter events",
                no_items: "This execution has no events.",
            };
            tab_table(
                frame,
                app,
                &view.events,
                texts,
                status,
                error,
                section,
                body,
            );
        }
        Tab::Input => render_document(frame, app, view, body, DocumentRead::Input),
        Tab::Output => render_document(frame, app, view, body, DocumentRead::Output),
    }
}

#[derive(Clone, Copy)]
enum DocumentRead {
    Input,
    Output,
}

/// The input or output as JSON in the shared text viewer; a notice when
/// the service holds none.
fn render_document(frame: &mut Frame, app: &App, view: &View, area: Rect, which: DocumentRead) {
    let (title, text, scroll, included) = match which {
        DocumentRead::Input => (
            "Input",
            &view.input,
            view.input_scroll,
            view.read.detail().and_then(|d| d.input_included),
        ),
        DocumentRead::Output => (
            "Output",
            &view.output,
            view.output_scroll,
            view.read.detail().and_then(|d| d.output_included),
        ),
    };
    if crate::ui::loading::render(
        frame,
        area,
        view.read.status(),
        &title.to_lowercase(),
        view.read.error(),
    ) {
        return;
    }
    if text.is_empty() {
        let notice = match (included, which) {
            (Some(false), _) => format!(
                "The {} of this execution is not kept.",
                title.to_lowercase()
            ),
            (_, DocumentRead::Output) => "This execution has no output yet.".to_string(),
            (_, DocumentRead::Input) => "This execution has no input.".to_string(),
        };
        frame.render_widget(
            Paragraph::new(notice).block(crate::ui::titled_block(title)),
            area,
        );
        return;
    }
    crate::text_viewer::render(
        frame,
        app,
        area,
        text,
        scroll,
        title,
        true,
        crate::ui::Highlight::Json,
    );
}

/// Keys of the entered execution. `None` when none is entered.
pub(crate) fn handle_action(app: &mut App, action: &Action) -> Option<bool> {
    app.stepfunctions_state.executions.execution.as_ref()?;
    if crate::text_viewer::handle_action(app, action) {
        return Some(true);
    }
    let normal = app.mode == Mode::Normal;
    let arn = app
        .stepfunctions_state
        .executions
        .execution
        .as_ref()?
        .source
        .arn
        .clone();
    let current = scope(app, &arn);
    let state = &mut app.stepfunctions_state.executions;
    let view = state.execution.as_mut()?;
    if normal {
        match action {
            Action::GoBack => {
                if view.read.is_busy() {
                    view.read.cancel();
                    view.clear();
                } else {
                    state.execution = None;
                    app.page_input.clear();
                    app.update_current_tab_breadcrumb();
                }
                return Some(true);
            }
            Action::Refresh => {
                if view.read.matches_scope(&current) {
                    view.clear();
                    view.read.request(current);
                } else {
                    state.execution = None;
                    app.update_current_tab_breadcrumb();
                }
                return Some(true);
            }
            Action::NextDetailTab | Action::PrevDetailTab => {
                view.tab = view.tab.step(*action == Action::NextDetailTab);
                app.page_input.clear();
                return Some(true);
            }
            Action::Yank => {
                app.clipboard.request_text(&arn);
                return Some(true);
            }
            _ => {}
        }
    }
    if view.tab != Tab::Events {
        return Some(document_key(view, action));
    }
    let keys = Keys {
        mode: &mut app.mode,
        page_input: &mut app.page_input,
        error_message: &mut app.error_message,
        error_scroll: &mut app.error_scroll,
        clipboard: &app.clipboard,
        selected_arn: None,
    };
    Some(crate::spec_table::input(&mut view.events, keys, action))
}

/// The scroll keys of the input or output; the viewer took its own.
fn document_key(view: &mut View, action: &Action) -> bool {
    let (text, scroll) = match view.tab {
        Tab::Input => (&view.input, &mut view.input_scroll),
        _ => (&view.output, &mut view.output_scroll),
    };
    let last = text.lines().count().saturating_sub(1);
    match action {
        Action::NextItem => *scroll = (*scroll + 1).min(last),
        Action::PrevItem => *scroll = scroll.saturating_sub(1),
        Action::PageDown | Action::ScrollDown => *scroll = (*scroll + 10).min(last),
        Action::PageUp | Action::ScrollUp => *scroll = scroll.saturating_sub(10),
        // A document: the filter keys have nothing to filter.
        Action::StartFilter => {}
        _ => return false,
    }
    true
}

/// Start and take the read of the entered execution. True when it changed.
pub(crate) async fn poll(app: &mut App) -> bool {
    let Some(arn) = app
        .stepfunctions_state
        .executions
        .execution
        .as_ref()
        .map(|view| view.source.arn.clone())
    else {
        return false;
    };
    let scope = scope(app, &arn);
    let config = app.aws.config.clone();
    let Some(view) = app.stepfunctions_state.executions.execution.as_mut() else {
        return false;
    };
    if !view.read.matches_scope(&scope) {
        // AWS context moved: drop the page with no late repaint.
        app.stepfunctions_state.executions.execution = None;
        app.update_current_tab_breadcrumb();
        return true;
    }
    let read = Box::pin(async move {
        StepFunctionsClient::new(config)
            .execution_detail(&arn)
            .await
            .map(Box::new)
            .map_err(|e| format!("{e:#}"))
    });
    let (moved, arrived) = view
        .read
        .drive(&scope, "Execution read failed", || read)
        .await;
    if arrived {
        view.clear();
        view.fill();
    }
    moved
}

#[cfg(test)]
mod tests;
