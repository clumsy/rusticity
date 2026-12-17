//! A list that opens a detail page: the VPC lists with pages, EKS and ECS
//! clusters, and Route 53 hosted zones. Each describes its own columns, tabs
//! and reads as a [`Page`];
//! listing, opening, refresh, Esc, Tab and `f`/`F`, `y`, polling and the
//! page frame (Details pane, tab ribbon, second ribbon) live here once. The
//! breadcrumb root, read keys and console links are the VPC ones unless a
//! page names its own.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context
//! and the resource. Entering, refreshing or leaving a level clears it at
//! once; nothing older is shown during a reload or after a failed one. A
//! change of the AWS context closes the page.
// Each page state is a public field of `App`, while `Page` names
// crate-private tables and keys; the bound never leaves the crate.
#![allow(private_bounds, private_interfaces)]
use super::list;
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    console::{component, ConsoleUrl},
    elb::{
        view::{frame_detail, summary},
        DetailRead,
    },
    keymap::{Action, Mode},
    list_read::ListRead,
    spec_table::{AnyTable, Keys, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    finder::{Resource, ResourceKind},
    pagination::Capped,
    AwsConfig,
};
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;

/// What a tab's own read changes in the page detail when it lands: its
/// section, rows or error.
pub(crate) type TabPatch<D> = Box<dyn FnOnce(&mut D) + Send>;
/// The own read of one tab (see [`Page::read_tab`]).
pub(crate) type TabRead<D> = Pin<Box<dyn Future<Output = TabPatch<D>> + Send>>;

/// A tab that reads on its own: waiting to be first shown, then reading,
/// then read.
enum TabState<D> {
    Waiting(TabRead<D>),
    Reading(crate::async_read::AsyncRead<TabPatch<D>>),
    Read,
}

/// What one VPC detail page adds to the shared list and page.
pub(crate) trait Page: Sized + 'static {
    /// A row of the list, and the identity of an entered page.
    type Row: Clone + Send + 'static;
    /// What the page read returns.
    type Detail: Send + 'static;

    const SERVICE: Service;
    /// The service in the breadcrumb, before [`Self::TITLE`].
    const ROOT: &'static str = "VPC";
    /// The read key of the list, such as `inventory:vpc-route-tables`.
    const LIST_KEY: &'static str;
    /// A page reads under `{READ_PREFIX}:{KIND}:{id}`.
    const READ_PREFIX: &'static str = "vpc";
    const KIND: &'static str;
    /// The list in the breadcrumb, such as `Route tables`.
    const TITLE: &'static str;
    /// The title of the pane above the tabs, as the console names it.
    const SUMMARY: &'static str = "Details";
    const LIST_TEXTS: Texts<'static>;
    /// The reads as their errors name them.
    const LIST_READ: &'static str;
    const PAGE_READ: &'static str;
    /// The VPC console list fragment, such as `RouteTables:`.
    const CONSOLE_LIST: &'static str = "";
    /// The VPC console page fragment before the ID, such as
    /// `RouteTableDetails:RouteTableId=`.
    const CONSOLE_PAGE: &'static str = "";

    /// The console page of the list, or of `entered`: the VPC console from
    /// [`Self::CONSOLE_LIST`] and [`Self::CONSOLE_PAGE`] unless overridden.
    fn console(region: &str, entered: Option<&Self::Row>) -> String {
        match entered {
            Some(row) => ConsoleUrl::regional(region, "/vpcconsole/home")
                .query("region", region)
                .fragment(format!(
                    "{}{}",
                    Self::CONSOLE_PAGE,
                    component(Self::id(row))
                ))
                .finish(),
            None => super::console_url_list(region, Self::CONSOLE_LIST),
        }
    }

    fn state(app: &App) -> &State<Self>;
    fn state_mut(app: &mut App) -> &mut State<Self>;
    /// The state and the shared table keys, borrowed apart (see `keys!`).
    fn split(app: &mut App, selected: Option<String>) -> (&mut State<Self>, Keys<'_>);

    /// The list as it opens: columns, sort and filter.
    fn list_table() -> Table<Self::Row>;
    fn id(row: &Self::Row) -> &str;
    fn arn(row: &Self::Row) -> &str;
    /// The entered resource in the breadcrumb: its ID, unless the console
    /// names it otherwise, such as a hosted zone by its domain name.
    fn label(row: &Self::Row) -> String {
        Self::id(row).to_string()
    }

    /// What Ctrl+L, bookmarks and history call the page, when it has a finder
    /// kind of its own.
    const FINDER: Option<ResourceKind> = None;
    /// The ID, name and ARN of a row as the finder knows it: the page's
    /// `id`, `label` and `arn` unless overridden.
    fn identity(row: &Self::Row) -> (&str, String, &str) {
        (Self::id(row), Self::label(row), Self::arn(row))
    }

    fn read_list(
        config: AwsConfig,
    ) -> impl Future<Output = anyhow::Result<Vec<Self::Row>>> + Send + 'static;
    /// The list read and whether it read every row. A page whose read stops
    /// at a cap says so here, and its title shows `+` after the count.
    fn read_capped(
        config: AwsConfig,
    ) -> impl Future<Output = anyhow::Result<Capped<Self::Row>>> + Send + 'static {
        let read = Self::read_list(config);
        async move { read.await.map(Capped::complete) }
    }
    fn read_page(
        config: AwsConfig,
        row: &Self::Row,
    ) -> impl Future<Output = anyhow::Result<Self::Detail>> + Send + 'static;
    /// The own read of tab `tab` (its index in `tabs().0`), when the page
    /// read left that tab's section unread in `detail`. It runs the first
    /// time the tab is shown, so a tab never opened is never read. None: the
    /// tab came with the page read.
    fn read_tab(
        _config: &AwsConfig,
        _row: &Self::Row,
        _detail: &Self::Detail,
        _tab: usize,
    ) -> Option<TabRead<Self::Detail>> {
        None
    }

    /// Empty tables on the first tab.
    fn new() -> Self;
    fn clear(&mut self);
    fn fill(&mut self, detail: &Self::Detail);
    /// Fill the tables of tab `tab` once its own read landed in `detail`.
    /// Every table by default; a page whose tables load more rows fills only
    /// that tab's, so another tab landing keeps the rows it loaded.
    fn fill_tab(&mut self, detail: &Self::Detail, _tab: usize) {
        self.fill(detail);
    }
    /// The table on screen, for preferences and sort.
    fn table(&self) -> &dyn AnyTable;
    fn table_mut(&mut self) -> &mut dyn AnyTable;
    /// Filter, paging and row keys on the table on screen.
    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool;
    /// Tab and Shift+Tab.
    fn move_tab(&mut self, forward: bool);
    /// The ribbon names and the tab on screen.
    fn tabs(&self) -> (&'static [&'static str], usize);
    /// The second ribbon of a tab that holds two tables.
    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        None
    }
    /// `f` and `F`: false on a tab with one table.
    fn move_table(&mut self, _forward: bool) -> bool {
        false
    }
    /// Why the table on screen is unavailable, after a successful read.
    fn section_error<'a>(&self, _detail: &'a Self::Detail) -> Option<&'a str> {
        None
    }
    /// `m` and Esc on a history read a page at a time (see
    /// [`crate::more`]): queue or cancel the read of the next page of the
    /// table on screen. True when the key was one of these.
    fn more_key(&mut self, _mode: Mode, _action: &Action, _scope: ReadScope) -> bool {
        false
    }
    /// Run the queued read of the next page of a history, and take a
    /// finished one. Returns whether the screen changed and the error of a
    /// failed read.
    fn read_more<'a>(
        &'a mut self,
        _config: AwsConfig,
        _source: &'a Self::Row,
        _scope: &'a ReadScope,
    ) -> impl Future<Output = crate::more::Polled> + Send + 'a {
        async { (false, None) }
    }
    /// The color of a list cell: the VPC state labels unless overridden.
    fn list_style(text: &str) -> Style {
        list::style(text)
    }
    /// The Details pane: the ID from the entered row, the rest only from the
    /// fresh read.
    fn fields(
        source: &Self::Row,
        detail: Option<&Self::Detail>,
        status: ReadStatus,
    ) -> Vec<(&'static str, String)>;
    /// The table of the tab on screen, in `area`.
    fn render(
        &self,
        frame: &mut Frame,
        app: &App,
        status: ReadStatus,
        error: Option<&str>,
        section: Option<&str>,
        area: Rect,
    );
}

/// The entered resource: its row, its read and the page tables, which it
/// derefs to.
pub struct View<P: Page> {
    /// Identity snapshot of the entered row.
    pub source: P::Row,
    pub(crate) read: DetailRead<P::Detail>,
    page: P,
    /// The own read of each tab, by index, set when the page read lands;
    /// none for a tab that came with it.
    tabs: Vec<Option<TabState<P::Detail>>>,
}

impl<P: Page> Deref for View<P> {
    type Target = P;
    fn deref(&self) -> &P {
        &self.page
    }
}

impl<P: Page> DerefMut for View<P> {
    fn deref_mut(&mut self) -> &mut P {
        &mut self.page
    }
}

/// Embedded at `app.<list>_state`.
pub struct State<P: Page> {
    pub(crate) list: Table<P::Row>,
    pub(crate) inventory: ListRead<P::Row>,
    pub view: Option<View<P>>,
    /// The ID whose page opens once the list is in (see `request_focus`).
    pub(crate) pending: Option<String>,
}

impl<P: Page> Default for State<P> {
    fn default() -> Self {
        Self {
            list: P::list_table(),
            inventory: ListRead::default(),
            view: None,
            pending: None,
        }
    }
}

impl<P: Page> State<P> {
    /// The status of the level on screen.
    pub(crate) fn load_status(&self) -> ReadStatus {
        match &self.view {
            Some(view) => view.read.status(),
            None => self.inventory.status(),
        }
    }

    /// Tests: drive the list read as the poll does.
    #[cfg(test)]
    pub(crate) async fn drive<F>(&mut self, scope: &ReadScope, what: &str, read: F) -> bool
    where
        F: Future<Output = anyhow::Result<Vec<P::Row>>> + Send + 'static,
    {
        list::drive(&mut self.inventory, &mut self.list, scope, what, read).await
    }

    /// Tests: drive a list read that may stop at a cap, as the poll does.
    #[cfg(test)]
    pub(crate) async fn drive_capped<F>(&mut self, scope: &ReadScope, what: &str, read: F) -> bool
    where
        F: Future<Output = anyhow::Result<Capped<P::Row>>> + Send + 'static,
    {
        list::drive_capped(&mut self.inventory, &mut self.list, scope, what, read).await
    }
}

/// The functions every page module offers, each the shared one of this
/// module for the page `$page`: `active`, `detail_active`, `request`,
/// `poll`, `breadcrumb`, `console_url`, `table`, `table_mut` and `render`,
/// and for tests `mark_loaded` and `selected_arn`; then each of `scope`,
/// `handle_action` and `table_focus_hint` named after it. A page module
/// names its page once instead of writing each.
macro_rules! surface {
    ($page:ty $(, $extra:ident)* $(,)?) => {
        pub fn active(app: &$crate::app::App) -> bool {
            $crate::vpc::page::active::<$page>(app)
        }

        /// True on an entered page.
        pub(crate) fn detail_active(app: &$crate::app::App) -> bool {
            $crate::vpc::page::detail_active::<$page>(app)
        }

        /// Input-handler safe: clears the rows at once and queues the read.
        pub fn request(app: &mut $crate::app::App) {
            $crate::vpc::page::request::<$page>(app)
        }

        /// Tests: the rows in the table count as a fresh list read.
        #[cfg(test)]
        pub(crate) fn mark_loaded(app: &mut $crate::app::App) {
            $crate::vpc::page::mark_loaded::<$page>(app)
        }

        /// Tests: the ARN `y` copies, the entered page, else the selected row.
        #[cfg(test)]
        pub(crate) fn selected_arn(app: &$crate::app::App) -> Option<String> {
            $crate::vpc::page::selected_arn::<$page>(app)
        }

        /// Drive the read of the level on screen; called for the owning tab only.
        pub async fn poll(app: &mut $crate::app::App) -> bool {
            $crate::vpc::page::poll::<$page>(app).await
        }

        pub fn breadcrumb(app: &$crate::app::App) -> Vec<String> {
            $crate::vpc::page::breadcrumb::<$page>(app)
        }

        /// The console page of the level on screen.
        pub fn console_url(app: &$crate::app::App) -> String {
            $crate::vpc::page::console_url::<$page>(app)
        }

        /// The table on screen, for preferences and sort.
        pub(crate) fn table(app: &$crate::app::App) -> &dyn $crate::spec_table::AnyTable {
            $crate::vpc::page::table::<$page>(app)
        }

        pub(crate) fn table_mut(
            app: &mut $crate::app::App,
        ) -> &mut dyn $crate::spec_table::AnyTable {
            $crate::vpc::page::table_mut::<$page>(app)
        }

        pub fn render(
            frame: &mut ratatui::Frame,
            app: &$crate::app::App,
            area: ratatui::layout::Rect,
        ) {
            $crate::vpc::page::render::<$page>(frame, app, area)
        }

        $($crate::vpc::page::surface!(@extra $page, $extra);)*
    };
    (@extra $page:ty, scope) => {
        #[cfg(test)]
        pub(crate) fn scope(app: &$crate::app::App) -> $crate::async_read::ReadScope {
            $crate::vpc::page::scope::<$page>(app)
        }
    };
    (@extra $page:ty, handle_action) => {
        pub fn handle_action(app: &mut $crate::app::App, action: &$crate::keymap::Action) -> bool {
            $crate::vpc::page::handle_action::<$page>(app, action)
        }
    };
    (@extra $page:ty, table_focus_hint) => {
        pub(crate) fn table_focus_hint(app: &$crate::app::App) -> Option<&'static str> {
            $crate::vpc::page::table_focus_hint::<$page>(app)
        }
    };
}
pub(crate) use surface;

/// The tab list of a page, written once: which table each tab shows, as
/// [`Page::table`], [`Page::table_mut`], [`Page::input`] and [`Page::tabs`]
/// read it. Written inside `impl Page`, in one of three forms:
///
/// - `tab_tables!(TABS => tags);` one table, under the one tab of `TABS`;
/// - `tab_tables!(Tab::NAMES, tab { Tab::Rules => rules, Tab::Tags => tags });`
///   one table per tab of the field `tab`;
/// - `tab_tables!(Tab::NAMES, (tab, rules) { (Tab::Acl, Rules::Inbound) =>
///   inbound, (Tab::Tags, _) => tags });` a tab that holds two tables
///   picks one by a second field, as [`Page::tables`] names them.
macro_rules! tab_tables {
    ($names:expr => $table:ident) => {
        fn table(&self) -> &dyn $crate::spec_table::AnyTable {
            &self.$table
        }

        fn table_mut(&mut self) -> &mut dyn $crate::spec_table::AnyTable {
            &mut self.$table
        }

        fn input(
            &mut self,
            keys: $crate::spec_table::Keys<'_>,
            action: &$crate::keymap::Action,
        ) -> bool {
            $crate::spec_table::input(&mut self.$table, keys, action)
        }

        fn tabs(&self) -> (&'static [&'static str], usize) {
            ($names, 0)
        }
    };
    ($names:expr, $tab:ident { $($on:pat => $table:ident),+ $(,)? }) => {
        fn table(&self) -> &dyn $crate::spec_table::AnyTable {
            match self.$tab {
                $($on => &self.$table,)+
            }
        }

        fn table_mut(&mut self) -> &mut dyn $crate::spec_table::AnyTable {
            match self.$tab {
                $($on => &mut self.$table,)+
            }
        }

        fn input(
            &mut self,
            keys: $crate::spec_table::Keys<'_>,
            action: &$crate::keymap::Action,
        ) -> bool {
            match self.$tab {
                $($on => $crate::spec_table::input(&mut self.$table, keys, action),)+
            }
        }

        fn tabs(&self) -> (&'static [&'static str], usize) {
            ($names, self.$tab as usize)
        }
    };
    // `self` cannot pass from one expansion to the next, so this form
    // repeats the one above with a pair to match on.
    ($names:expr, ($tab:ident, $second:ident) { $($on:pat => $table:ident),+ $(,)? }) => {
        fn table(&self) -> &dyn $crate::spec_table::AnyTable {
            match (self.$tab, self.$second) {
                $($on => &self.$table,)+
            }
        }

        fn table_mut(&mut self) -> &mut dyn $crate::spec_table::AnyTable {
            match (self.$tab, self.$second) {
                $($on => &mut self.$table,)+
            }
        }

        fn input(
            &mut self,
            keys: $crate::spec_table::Keys<'_>,
            action: &$crate::keymap::Action,
        ) -> bool {
            match (self.$tab, self.$second) {
                $($on => $crate::spec_table::input(&mut self.$table, keys, action),)+
            }
        }

        fn tabs(&self) -> (&'static [&'static str], usize) {
            ($names, self.$tab as usize)
        }
    };
}

pub(crate) use tab_tables;

pub(crate) fn active<P: Page>(app: &App) -> bool {
    app.service_selected && app.current_service == P::SERVICE
}

/// True on an entered page.
pub(crate) fn detail_active<P: Page>(app: &App) -> bool {
    active::<P>(app) && P::state(app).view.is_some()
}

/// Status bar label for `f`/`F` while the tab holds two tables.
pub(crate) fn table_focus_hint<P: Page>(app: &App) -> Option<&'static str> {
    let view = P::state(app).view.as_ref()?;
    (active::<P>(app) && view.tables().is_some()).then_some("next / previous table")
}

pub(crate) fn scope<P: Page>(app: &App) -> ReadScope {
    ReadScope::from_app(app, P::LIST_KEY)
}

fn page_key<P: Page>(row: &P::Row) -> String {
    format!("{}:{}:{}", P::READ_PREFIX, P::KIND, P::id(row))
}

pub(crate) fn view_scope<P: Page>(app: &App) -> Option<ReadScope> {
    let view = P::state(app).view.as_ref()?;
    Some(ReadScope::from_app(app, page_key::<P>(&view.source)))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub(crate) fn request<P: Page>(app: &mut App) {
    let scope = scope::<P>(app);
    let state = P::state_mut(app);
    state.view = None;
    state.pending = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded<P: Page>(app: &mut App) {
    let scope = scope::<P>(app);
    P::state_mut(app).inventory.mark_loaded(scope);
}

fn open<P: Page>(app: &mut App) {
    let state = P::state(app);
    let rows = state.list.filtered();
    let Some(row) = state.list.rows.get_selected(&rows).map(|r| (*r).clone()) else {
        return;
    };
    if P::id(&row).is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, page_key::<P>(&row));
    P::state_mut(app).view = Some(View {
        source: row,
        read: DetailRead::requested(scope),
        page: P::new(),
        tabs: Vec::new(),
    });
    app.update_current_tab_breadcrumb();
}

fn close<P: Page>(app: &mut App) {
    P::state_mut(app).view = None;
    app.update_current_tab_breadcrumb();
}

/// The entered resource, else the selected row.
pub(crate) fn selected<P: Page>(app: &App) -> Option<&P::Row> {
    let state = P::state(app);
    match &state.view {
        Some(view) => Some(&view.source),
        None => state.list.filtered().get(state.list.rows.selected).copied(),
    }
}

/// The entered resource, else the selected row, as the finder names it.
/// None for a page without a finder kind or a row without an ID.
pub(crate) fn finder_resource<P: Page>(app: &App, region: &str) -> Option<Resource> {
    let kind = P::FINDER?;
    let (id, name, arn) = P::identity(selected::<P>(app)?);
    (!id.is_empty()).then(|| Resource {
        kind,
        id: id.to_string(),
        name,
        arn: arn.to_string(),
        region: region.to_string(),
    })
}

/// The ARN `y` copies: the entered resource, else the selected row.
pub(crate) fn selected_arn<P: Page>(app: &App) -> Option<String> {
    selected::<P>(app)
        .map(|row| P::arn(row).to_string())
        .filter(|arn| !arn.is_empty())
}

/// A finder or bookmark open: read the list, then open the page of `id`.
pub(crate) fn request_focus<P: Page>(app: &mut App, id: &str) {
    request::<P>(app);
    P::state_mut(app).pending = Some(id.to_string());
}

/// Once the list is in, open the page `request_focus` asked for: the list
/// keeps only its row. A missing one fails the list read and says so.
pub(crate) fn open_pending<P: Page>(app: &mut App) {
    let state = P::state_mut(app);
    if !state.inventory.status().is_ready() {
        return;
    }
    let Some(target) = state.pending.take() else {
        return;
    };
    if list::isolate(&mut state.inventory, &mut state.list, &target, P::id) {
        open::<P>(app);
    }
}

fn refresh<P: Page>(app: &mut App) {
    match view_scope::<P>(app) {
        None => request::<P>(app),
        Some(scope) => {
            let view = P::state_mut(app).view.as_mut().unwrap();
            if view.read.matches_scope(&scope) {
                view.page.clear();
                view.read.request(scope);
            } else {
                close::<P>(app);
            }
        }
    }
}

/// Esc: cancel a running read, else go up one level.
fn back<P: Page>(app: &mut App) -> bool {
    let scope = view_scope::<P>(app);
    let state = P::state_mut(app);
    if let Some(view) = &mut state.view {
        if view.read.is_busy() {
            view.read.cancel();
            view.page.clear();
        } else if scope.is_some_and(|s| view.page.more_key(Mode::Normal, &Action::GoBack, s)) {
            // A read of more rows was running: only it is cancelled.
        } else {
            close::<P>(app);
        }
        return true;
    }
    if state.inventory.is_busy() {
        state.pending = None;
        state.inventory.cancel(&mut state.list.rows);
        return true;
    }
    false
}

pub(crate) fn handle_action<P: Page>(app: &mut App, action: &Action) -> bool {
    if !active::<P>(app)
        || !matches!(
            app.mode,
            Mode::Normal | Mode::FilterInput | Mode::ErrorModal
        )
    {
        return false;
    }
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh::<P>(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh::<P>(app);
                return true;
            }
            Action::GoBack => return back::<P>(app),
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    let normal = app.mode == Mode::Normal;
    let selected = crate::spec_table::on_yank(action, || selected_arn::<P>(app));
    if P::state(app).view.is_none() {
        if normal && *action == Action::Select {
            open::<P>(app);
            return true;
        }
        if *action == Action::OpenColumnSelector {
            return false;
        }
        let (state, keys) = P::split(app, selected);
        return crate::spec_table::input(&mut state.list, keys, action);
    }
    let more_scope = view_scope::<P>(app);
    let (state, keys) = P::split(app, selected);
    let view = state.view.as_mut().unwrap();
    if normal {
        match action {
            Action::NextDetailTab | Action::PrevDetailTab => {
                view.page.move_tab(*action == Action::NextDetailTab);
                return true;
            }
            Action::NextTableFocus | Action::PrevTableFocus
                if view.page.move_table(*action == Action::NextTableFocus) =>
            {
                return true;
            }
            Action::Yank => {
                let arn = P::arn(&view.source).to_string();
                keys.clipboard.request_text(&arn);
                return true;
            }
            Action::OpenColumnSelector => return false,
            _ => {}
        }
    }
    if let Some(scope) = more_scope.filter(|_| normal) {
        if view.page.more_key(Mode::Normal, action, scope) {
            return true;
        }
    }
    view.page.input(keys, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub(crate) async fn poll<P: Page>(app: &mut App) -> bool {
    let scope = scope::<P>(app);
    // Both reads are boxed: an SDK read future can take tens of KiB, and
    // inline it would grow every poll future that awaits this one.
    let list_read = Box::pin(P::read_capped(app.aws.config.clone()));
    let state = P::state_mut(app);
    let changed = list::drive_capped(
        &mut state.inventory,
        &mut state.list,
        &scope,
        P::LIST_READ,
        list_read,
    )
    .await;
    if changed {
        open_pending::<P>(app);
    }
    let Some(scope) = view_scope::<P>(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = P::state_mut(app).view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close::<P>(app);
        return true;
    }
    let read = Box::pin(P::read_page(config.clone(), &view.source));
    let (moved, arrived) = view
        .read
        .drive(&scope, P::PAGE_READ, || async move {
            read.await.map(Box::new).map_err(|e| format!("{e:#}"))
        })
        .await;
    if arrived {
        let View {
            read,
            page,
            tabs,
            source,
            ..
        } = view;
        page.clear();
        tabs.clear();
        if let Some(detail) = read.detail() {
            page.fill(detail);
            *tabs = (0..page.tabs().0.len())
                .map(|tab| P::read_tab(&config, source, detail, tab).map(TabState::Waiting))
                .collect();
        }
    }
    let tabbed = read_tabs::<P>(view, &scope).await;
    let View { source, page, .. } = view;
    let (more, error) = page.read_more(config, source, &scope).await;
    if let Some(error) = error {
        crate::more::show_error(app, error);
    }
    changed | moved | more | tabbed
}

/// Start the own read of the tab on screen the first time it is shown, and
/// apply each one that landed. True when the screen changed.
async fn read_tabs<P: Page>(view: &mut View<P>, scope: &ReadScope) -> bool {
    let at = view.page.tabs().1;
    let mut changed = false;
    if let Some(slot) = view.tabs.get_mut(at) {
        if let Some(TabState::Waiting(_)) = slot {
            let Some(TabState::Waiting(read)) = slot.take() else {
                unreachable!()
            };
            let mut reading = crate::async_read::AsyncRead::requested(scope.clone());
            reading.start(async move { Ok(read.await) });
            *slot = Some(TabState::Reading(reading));
            changed = true;
        }
    }
    let mut landed = Vec::new();
    for (tab, slot) in view.tabs.iter_mut().enumerate() {
        if let Some(TabState::Reading(reading)) = slot {
            if let Some(result) = reading.take_ready(scope).await {
                *slot = Some(TabState::Read);
                if let Ok(patch) = result {
                    landed.push((tab, patch));
                }
                changed = true;
            }
        }
    }
    if let Some(detail) = view.read.detail_mut() {
        for (tab, patch) in landed {
            patch(detail);
            view.page.fill_tab(detail, tab);
        }
    }
    changed
}

/// The rows of a section read on its own: none until it is read or when
/// its read failed.
pub(crate) fn lazy_rows<T: Clone>(section: &rusticity_core::call::Lazy<Vec<T>>) -> Vec<T> {
    match section {
        Some(Ok(rows)) => rows.clone(),
        _ => Vec::new(),
    }
}

/// Why a section read on its own is unavailable, when its read failed.
pub(crate) fn lazy_error<T>(section: &rusticity_core::call::Lazy<T>) -> Option<&String> {
    match section {
        Some(Err(error)) => Some(error),
        _ => None,
    }
}

/// A tab's own read: `read`, then `set` puts what it read in the detail.
pub(crate) fn tab_read<D: 'static, T: Send + 'static>(
    read: impl Future<Output = T> + Send + 'static,
    set: fn(&mut D, T),
) -> TabRead<D> {
    Box::pin(async move {
        let value = read.await;
        Box::new(move |detail: &mut D| set(detail, value)) as TabPatch<D>
    })
}

/// Tests: the own read of tab `tab` is `read`, as if the page read had
/// left it unread.
#[cfg(test)]
pub(crate) fn set_tab_read<P: Page>(app: &mut App, tab: usize, read: TabRead<P::Detail>) {
    let view = P::state_mut(app).view.as_mut().expect("a page is open");
    if view.tabs.len() <= tab {
        view.tabs.resize_with(tab + 1, || None);
    }
    view.tabs[tab] = Some(TabState::Waiting(read));
}

pub(crate) fn breadcrumb<P: Page>(app: &App) -> Vec<String> {
    let mut parts = vec![P::ROOT.to_string(), P::TITLE.to_string()];
    if let Some(view) = &P::state(app).view {
        parts.push(P::label(&view.source));
    }
    parts
}

/// The console page of the level on screen.
pub(crate) fn console_url<P: Page>(app: &App) -> String {
    let entered = P::state(app).view.as_ref().map(|view| &view.source);
    P::console(&app.aws.config.region, entered)
}

/// The table on screen, for preferences and sort.
pub(crate) fn table<P: Page>(app: &App) -> &dyn AnyTable {
    let state = P::state(app);
    match &state.view {
        Some(view) => view.page.table(),
        None => &state.list,
    }
}

pub(crate) fn table_mut<P: Page>(app: &mut App) -> &mut dyn AnyTable {
    let state = P::state_mut(app);
    match &mut state.view {
        Some(view) => view.page.table_mut(),
        None => &mut state.list,
    }
}

/// The list, else the page: the Details pane, the tab ribbon below it, the
/// second ribbon of a tab with two tables, then the table on screen.
pub(crate) fn render<P: Page>(frame: &mut Frame, app: &App, area: Rect) {
    let state = P::state(app);
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            P::LIST_TEXTS,
            state.inventory.status(),
            state.inventory.error(),
            P::list_style,
            area,
        );
        return;
    };
    let status = view.read.status();
    let header = summary(
        P::SUMMARY,
        P::fields(&view.source, view.read.detail(), status),
    );
    // Tab names alone: a count would mean reading every tab up front.
    let (names, selected) = view.page.tabs();
    let tabs: Vec<(&str, usize)> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let mut body = frame_detail(frame, header, &tabs, selected, area);
    if let Some((names, selected)) = view.page.tables() {
        let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(body);
        let ribbon: Vec<(&str, usize)> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        crate::ui::render_tabs(frame, parts[0], &ribbon, &selected);
        body = parts[1];
    }
    // A tab whose own read has not landed shows that it reads.
    let status = match view.tabs.get(selected) {
        Some(Some(TabState::Waiting(_))) => ReadStatus::Loading {
            started: std::time::Instant::now(),
        },
        Some(Some(TabState::Reading(reading))) => reading.status(),
        _ => status,
    };
    let section = view.read.detail().and_then(|d| view.page.section_error(d));
    view.page
        .render(frame, app, status, view.read.error(), section, body);
}
