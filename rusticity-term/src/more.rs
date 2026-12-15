//! Read the next page of a history on demand. A history tab reads its newest
//! page when the page opens and keeps the token of the next one in its table
//! (`rows.next_token`, which makes the title `(25+)`). `m` reads one more page
//! and appends it. The read is cancelable (Esc) and scoped like the page's own
//! read: leaving the page, or a change of the AWS context, drops it.
use crate::{
    app::App,
    async_read::{AsyncRead, ReadScope},
    keymap::{Action, Mode},
    spec_table::Table,
};
use rusticity_core::Page;
use std::future::Future;

/// What polling the read of more rows tells: whether the screen changed
/// and the error of a failed read.
pub(crate) type Polled = (bool, Option<String>);

/// The read of the next page of one table.
pub(crate) struct More<T> {
    read: AsyncRead<Page<T>>,
}

impl<T> Default for More<T> {
    fn default() -> Self {
        Self {
            read: AsyncRead::default(),
        }
    }
}

impl<T> More<T> {
    /// A queued or running read; Esc cancels it.
    pub(crate) fn is_busy(&self) -> bool {
        self.read.is_busy()
    }

    /// Esc: drop the read; the rows and the token stay for another try.
    pub(crate) fn cancel(&mut self) {
        self.read.cancel();
    }

    /// Queue the read of the page after the rows on hand. False when one is
    /// busy or no page remains.
    pub(crate) fn request(&mut self, table: &Table<T>, scope: ReadScope) -> bool
    where
        T: 'static,
    {
        if self.read.is_busy() || table.rows.next_token.is_none() {
            return false;
        }
        self.read.request(scope);
        true
    }
}

impl<T: Send + 'static> More<T> {
    /// Start a queued read from the token of `table` and append a finished
    /// one. Returns whether the screen changed and the error of a failed
    /// read, which keeps the rows and the token.
    pub(crate) async fn poll<F, Fut>(
        &mut self,
        table: &mut Table<T>,
        scope: &ReadScope,
        what: &str,
        fetch: F,
    ) -> Polled
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = Result<Page<T>, String>> + Send + 'static,
    {
        if self.read.invalidate_if_changed(scope) {
            return (false, None);
        }
        let mut changed = false;
        if self.read.is_pending() {
            match table.rows.next_token.clone() {
                Some(token) => changed = self.read.start(fetch(token)),
                None => self.read.cancel(),
            }
        }
        let Some(result) = self.read.take_ready(scope).await else {
            return (changed, None);
        };
        match result {
            Ok((rows, next)) => {
                table.rows.items.extend(rows);
                table.rows.next_token = next;
                (true, None)
            }
            Err(error) => (
                true,
                Some(crate::elb::clean(
                    &error.into_message(&format!("{what} read failed")),
                )),
            ),
        }
    }
}

/// The keys of a table read a page at a time, on screen in Normal mode:
/// `m` queues the read of the next page, Esc cancels a running one. True
/// when the key was one of these (so the page takes no other action).
pub(crate) fn key<T: 'static>(
    mode: Mode,
    action: &Action,
    more: &mut More<T>,
    table: &Table<T>,
    scope: ReadScope,
) -> bool {
    match action {
        Action::LoadMore if mode == Mode::Normal => {
            more.request(table, scope);
            true
        }
        Action::GoBack if mode == Mode::Normal && more.is_busy() => {
            more.cancel();
            true
        }
        _ => false,
    }
}

/// True when the table on screen has more pages to read: the status bar
/// offers `m`.
pub(crate) fn available(app: &App) -> bool {
    use crate::app::Service;
    match app.current_service {
        Service::CodeBuildProjects => crate::codebuild::table(app).more(),
        Service::CodePipelinePipelines => crate::codepipeline::table(app).more(),
        Service::GlueJobs => crate::glue::table(app).more(),
        Service::AthenaWorkgroups => crate::athena::table(app).more(),
        _ => false,
    }
}

/// Show the error of a failed read of more rows; the rows stay.
pub(crate) fn show_error(app: &mut App, error: String) {
    app.error_message = Some(error);
    app.error_scroll = 0;
    app.mode = Mode::ErrorModal;
}

#[cfg(test)]
mod tests;
