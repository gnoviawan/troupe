use std::collections::BTreeSet;

use model::workspace::Tab;
use model::{Effect, Level};

use super::{Request, Workspace};

/// The aggregate bulk-close confirmation (`useBulkTabClose`): every target, how many
/// terminals and dirty editors it covers, and whether its saves are on the wire.
#[derive(Clone, Debug, PartialEq)]
pub struct BulkClose {
    /// The project these captured tabs belong to. A project switch must never let them
    /// resolve against the newly visible project's tree.
    pub project: String,
    /// Target pane when initiated from a pane's tab bar menu, keeping duplicate tabs in other panes open.
    pub pane: Option<String>,
    /// This operation's unique token, matched by the editor host when its saves finish.
    pub token: u64,
    pub tabs: Vec<Tab>,
    pub terminal_count: usize,
    pub dirty_paths: Vec<String>,
    /// The dirty editors the confirm covered, recomputed when it was pressed. Editors dirtied
    /// later are not in this set and are skipped rather than discarded.
    pub approved_dirty_paths: BTreeSet<String>,
    pub saving: bool,
}

impl Workspace {
    /// `Close Other …` / `Close All …`: close these targets through one aggregate
    /// confirmation when any terminal or dirty editor needs one; otherwise close them now.
    pub fn close_many(&mut self, tab_ids: Vec<String>) {
        self.close_many_with_pane(None, tab_ids);
    }

    pub fn close_many_in_pane(&mut self, pane: &str, tab_ids: Vec<String>) {
        self.close_many_with_pane(Some(pane.to_owned()), tab_ids);
    }

    fn close_many_with_pane(&mut self, pane: Option<String>, tab_ids: Vec<String>) {
        self.tab_menu = None;
        let (asks, tabs): (Vec<Tab>, Vec<Tab>) = tab_ids
            .iter()
            .filter_map(|id| self.tab_in(pane.as_deref(), id))
            .partition(|tab| self.asks.as_deref() == Some(tab.id()));
        self.logs.push(Effect::Log {
            level: Level::Info,
            source: "WorkspaceTabBar.bulkClose".to_owned(),
            message: format!("bulk close requested: {} tab(s)", tabs.len()),
        });
        if tabs.is_empty() {
            // It is the only one that was meant.
            self.requests.extend(asks.first().map(|tab| Request::AskToClose { tab: tab.id().to_owned() }));
            return;
        }
        let terminal_count = tabs.iter().filter(|tab| matches!(tab, Tab::Terminal { .. })).count();
        let dirty_paths = self.dirty_editor_paths(&tabs);
        if (self.confirm_terminal_close && terminal_count > 0) || !dirty_paths.is_empty() {
            if self.bulk_close.is_some() {
                self.logs.push(Effect::Log {
                    level: Level::Warn,
                    source: "WorkspaceLayout.bulkClose".to_owned(),
                    message: "bulk close requested while an aggregate close dialog is already open".to_owned(),
                });
                return;
            }
            let token = self.next_bulk_close_token;
            self.next_bulk_close_token += 1;
            self.bulk_close = Some(BulkClose {
                project: self.store.active_project_id.clone(),
                pane,
                token,
                tabs,
                terminal_count,
                dirty_paths,
                approved_dirty_paths: BTreeSet::new(),
                saving: false,
            });
            return;
        }
        self.close_bulk_tabs_now(pane.as_deref(), &tabs, &BTreeSet::new());
    }

    /// Currently dirty targeted editors, recomputed when a bulk action executes rather than
    /// trusting the paths captured when its dialog opened (`bulkApprovedDirtyPaths`).
    fn dirty_editor_paths(&self, tabs: &[Tab]) -> Vec<String> {
        tabs.iter()
            .filter_map(|tab| match tab {
                Tab::Editor { file_path, .. } if self.files.get(file_path).is_some_and(|f| f.needs_attention()) => Some(file_path.clone()),
                _ => None,
            })
            .collect()
    }

    fn close_bulk_tabs_now(&mut self, pane: Option<&str>, tabs: &[Tab], approved_dirty: &BTreeSet<String>) {
        let mut skipped_dirty = false;
        for tab in tabs {
            if let Some(current) = self.tab_in(pane, tab.id()) {
                if let Tab::Editor { file_path, .. } = &current
                    && self.files.get(file_path).is_some_and(|f| f.needs_attention())
                    && !approved_dirty.contains(file_path)
                {
                    skipped_dirty = true;
                    continue;
                }
                self.close_now(pane, &current);
            }
        }
        if skipped_dirty {
            self.logs.push(Effect::Log {
                level: Level::Warn,
                source: "WorkspaceLayout.bulkClose".to_owned(),
                message: "bulk close: skipped an editor that became dirty after confirmation".to_owned(),
            });
        }
    }

    fn clear_stale_bulk_close(&mut self) {
        let stale = self
            .bulk_close
            .as_ref()
            .is_some_and(|bulk| bulk.project != self.store.active_project_id);
        if stale {
            self.bulk_close = None;
            self.logs.push(Effect::Log {
                level: Level::Warn,
                source: "WorkspaceLayout.bulkClose".to_owned(),
                message: "discarded a bulk close belonging to another project".to_owned(),
            });
        }
    }

    /// The aggregate dialog's confirm. Dirty editors save first; everything else closes now.
    pub fn bulk_close_confirm(&mut self) {
        self.clear_stale_bulk_close();
        let Some(snapshot) = self.bulk_close.as_ref().map(|bulk| (bulk.token, bulk.tabs.clone(), bulk.dirty_paths.is_empty(), bulk.saving)) else {
            return;
        };
        let (token, tabs, terminal_only, saving) = snapshot;
        if saving {
            return;
        }
        if terminal_only {
            if let Some(bulk) = self.bulk_close.take() {
                // Nothing dirty was confirmed here: an editor dirtied while this dialog was open
                // keeps its tab, as React's empty NO_APPROVED_DIRTY set does.
                self.close_bulk_tabs_now(bulk.pane.as_deref(), &bulk.tabs, &BTreeSet::new());
            }
            return;
        }
        let approved_dirty: BTreeSet<String> = self.dirty_editor_paths(&tabs).into_iter().collect();
        if let Some(bulk) = self.bulk_close.as_mut() {
            bulk.saving = true;
            bulk.approved_dirty_paths = approved_dirty;
        }
        self.requests.push(Request::SaveAndCloseBulk { token, tabs });
    }

    /// The aggregate dialog's Don't Save: every target closes, dropping the dirty drafts it covered.
    pub fn bulk_close_discard(&mut self) {
        self.clear_stale_bulk_close();
        let approved_dirty = self.bulk_close.as_ref().map(|bulk| {
            if bulk.dirty_paths.is_empty() {
                BTreeSet::new()
            } else {
                self.dirty_editor_paths(&bulk.tabs).into_iter().collect()
            }
        });
        if let (Some(bulk), Some(approved_dirty)) = (self.bulk_close.take(), approved_dirty) {
            self.close_bulk_tabs_now(bulk.pane.as_deref(), &bulk.tabs, &approved_dirty);
        }
    }

    pub fn bulk_close_cancel(&mut self) {
        self.clear_stale_bulk_close();
        if self.bulk_close.as_ref().is_some_and(|bulk| !bulk.saving) {
            self.bulk_close = None;
        }
    }

    /// Every bulk save landed: the confirmed tabs close together.
    pub fn bulk_close_saved(&mut self, token: u64) {
        self.clear_stale_bulk_close();
        if self.bulk_close.as_ref().is_some_and(|bulk| bulk.token != token) {
            self.logs.push(Effect::Log {
                level: Level::Warn,
                source: "WorkspaceLayout.bulkClose".to_owned(),
                message: "ignored a bulk save completion that did not match the pending close".to_owned(),
            });
            return;
        }
        if let Some(bulk) = self.bulk_close.take() {
            let approved_dirty = bulk.approved_dirty_paths.clone();
            self.close_bulk_tabs_now(bulk.pane.as_deref(), &bulk.tabs, &approved_dirty);
        }
    }

    /// A bulk save failed before any tab closed.
    pub fn bulk_close_failed(&mut self, token: u64) {
        if self.bulk_close.as_ref().is_some_and(|bulk| bulk.token != token) {
            self.logs.push(Effect::Log {
                level: Level::Warn,
                source: "WorkspaceLayout.bulkClose".to_owned(),
                message: "ignored a bulk save failure that did not match the pending close".to_owned(),
            });
            return;
        }
        self.bulk_close = None;
    }
}
