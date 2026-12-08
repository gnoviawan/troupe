//! `GitHistoryView`'s keyboard and the detail pane's actions: on the commit list, Up and Down
//! move the selection, Return opens the selected commit's first changed file, Cmd/Ctrl+C
//! copies its full hash, Escape hides the details and `/` focuses the filter; in the filter,
//! Escape clears it (then returns to the list) and Down or Return go to the list. A double
//! click on a row opens its first file. The detail pane copies the hash and selects a parent.

use rune::{Key, KeyEvent, Tx};
use ui::overlay::ToastKind;

use crate::State;
use crate::git_history::Read;

/// The filter field of the History toolbar.
pub const FILTER: &str = "git-history-filter";
/// `onSelectCommit`'s toast for a parent the log did not load.
pub const OUTSIDE_HISTORY: &str = "That commit is outside the loaded history.";

/// The commit list's element, which takes the list's keys: one per History tab.
pub fn list_key(tab_id: &str) -> String {
    format!("git-history-rows-{tab_id}")
}

/// A commit row's element.
pub fn row_key(hash: &str) -> String {
    format!("git-commit-{hash}")
}

impl State {
    /// `select`: the commit selected and scrolled into view. The detail pane keeps its
    /// toggle, as React's `select` leaves `detailOpen` alone.
    fn history_select(&mut self, cwd: &str, hash: &str, tx: &mut Tx) {
        let hidden = self.history_filters(cwd).detail_hidden;
        self.select_commit(cwd, hash);
        self.history
            .filters
            .entry(cwd.to_owned())
            .or_default()
            .detail_hidden = hidden;
        tx.scroll_into_view(row_key(hash));
    }

    /// `moveSelection`: one row up or down the shown commits, the first when none is
    /// selected. False when the list shows none.
    pub(crate) fn history_move(&mut self, cwd: &str, delta: isize, tx: &mut Tx) -> bool {
        let visible: Vec<String> = self
            .visible_commits(cwd)
            .iter()
            .map(|c| c.hash.clone())
            .collect();
        if visible.is_empty() {
            return false;
        }
        let selected = self.history.selected.get(cwd);
        let next = match visible.iter().position(|h| Some(h) == selected) {
            None => 0,
            Some(at) => at.saturating_add_signed(delta).min(visible.len() - 1),
        };
        let hash = visible[next].clone();
        self.history_select(cwd, &hash, tx);
        true
    }

    /// `openFirstFile`: the first changed file of `hash`, once its detail has loaded.
    pub(crate) fn history_open_first_file(&mut self, cwd: &str, hash: &str) {
        let first = match self.history.details.get(&(cwd.to_owned(), hash.to_owned())) {
            Some(Read::Ready(detail)) => detail.files.first().cloned(),
            _ => None,
        };
        match first {
            Some(file) => self.open_commit_file(cwd, hash, &file),
            None => log::debug!("[git-history] open first file: the detail has no file yet"),
        }
    }

    /// `copyHash`: the full hash on the clipboard, with a toast naming the short one.
    pub(crate) fn history_copy_hash(&mut self, hash: &str, tx: &mut Tx) {
        tx.copy(hash.to_owned());
        let short = &hash[..hash.len().min(7)];
        self.toasts.push(
            self.now,
            ToastKind::Success,
            format!("Copied {short}"),
            None,
        );
    }

    /// `onSelectCommit`: a parent in the loaded log is selected; one outside it is not there
    /// to select, and a toast says so.
    pub(crate) fn history_pick_commit(&mut self, cwd: &str, hash: &str, tx: &mut Tx) {
        let loaded = matches!(self.history.log.get(cwd), Some(Read::Ready(commits)) if commits.iter().any(|c| c.hash == hash));
        if loaded {
            self.history_select(cwd, hash, tx);
        } else {
            log::info!("[git-history] parent outside the loaded history");
            self.toasts
                .push(self.now, ToastKind::Info, OUTSIDE_HISTORY, None);
        }
    }

    /// `handleListKeyDown` and the tab's `handleKeyDown`, from the commit list. True when the
    /// key was the list's.
    pub(crate) fn history_list_key(&mut self, cwd: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
        let selected = self.history.selected.get(cwd).cloned();
        match &key.key {
            Key::Down => self.history_move(cwd, 1, tx),
            Key::Up => self.history_move(cwd, -1, tx),
            Key::Enter if !key.mods.cmd => {
                if let Some(hash) = selected {
                    self.history_open_first_file(cwd, &hash);
                }
                true
            }
            Key::Command(c) if c.eq_ignore_ascii_case(&'c') => {
                // A text selection copies itself.
                let Some(hash) = selected.filter(|_| tx.text_selection().is_none()) else {
                    return false;
                };
                self.history_copy_hash(&hash, tx);
                true
            }
            Key::Escape if !self.history_filters(cwd).detail_hidden => {
                self.history
                    .filters
                    .entry(cwd.to_owned())
                    .or_default()
                    .detail_hidden = true;
                true
            }
            Key::Text(t) if t == "/" && !key.mods.cmd => {
                tx.focus(FILTER, true);
                true
            }
            _ => false,
        }
    }

    /// `handleFilterKeyDown`: Escape clears the filter, or with none goes back to the list;
    /// Down and Return go to the list, selecting its first commit when the selection is
    /// filtered out.
    pub(crate) fn history_filter_key(
        &mut self,
        cwd: &str,
        tab_id: &str,
        key: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        match key.key {
            Key::Escape => {
                let filters = self.history.filters.entry(cwd.to_owned()).or_default();
                if filters.query.text.is_empty() {
                    tx.focus(list_key(tab_id), true);
                } else {
                    filters.query.clear();
                }
                true
            }
            Key::Down | Key::Enter => {
                let visible: Vec<String> = self
                    .visible_commits(cwd)
                    .iter()
                    .map(|c| c.hash.clone())
                    .collect();
                let selected = self.history.selected.get(cwd);
                if let Some(first) = visible.first()
                    && !visible.iter().any(|h| Some(h) == selected)
                {
                    let first = first.clone();
                    self.history_select(cwd, &first, tx);
                }
                tx.focus(list_key(tab_id), true);
                true
            }
            _ => false,
        }
    }
}
