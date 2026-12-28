//! Tabs that are closed with Save: each waits for its file's save and then closes in its pane.

use model::workspace::{self as store, Event};

use super::{Request, Workspace};

/// An editor tab that waits for its file's save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClosingTab {
    project: String,
    path: String,
    pane: String,
}

/// `from` was renamed in `project`: the tabs that wait for it follow.
pub(super) fn rename(closing: &mut [ClosingTab], project: &str, from: &str, to: &str) {
    for closing in closing.iter_mut().filter(|closing| closing.project == project && closing.path == from) {
        to.clone_into(&mut closing.path);
    }
}

impl Workspace {
    /// The unsaved-changes dialog's Save: the app writes the draft, then [`Self::saved`].
    pub fn save_and_close(&mut self) {
        let pane = self.confirm_close_pane.take();
        let Some(path) = self.confirm_close.take() else {
            return;
        };
        if let Some(pane) = pane {
            let closing = ClosingTab { project: self.store.active_project_id.clone(), path: path.clone(), pane };
            if !self.closing.contains(&closing) {
                self.closing.push(closing);
            }
        }
        let content = self
            .files
            .get(&path)
            .and_then(|f| f.draft_content.clone())
            .unwrap_or_default();
        self.requests.push(Request::SaveAndClose { path, content });
    }

    /// The draft of `path` reached the disk: the file is clean and the tabs that waited for it
    /// close, each in its own pane. One of a project that was left stays open.
    pub fn saved(&mut self, path: &str) {
        for closing in self.closing.extract_if(.., |closing| closing.path == path).collect::<Vec<_>>() {
            if closing.project == self.store.active_project_id {
                self.close_editor(path, Some(&closing.pane));
            }
        }
        // The dialog may ask about a tab that is gone now.
        if self.confirm_close.as_deref() == Some(path) && self.tab_in(self.confirm_close_pane.as_deref(), &store::editor_tab_id(path)).is_none() {
            self.cancel_close();
        }
    }

    /// The draft of `path` could not be saved: its tabs stay.
    pub fn save_failed(&mut self, path: &str) {
        self.closing.retain(|closing| closing.path != path);
    }

    /// `path` can't be saved from the dialog: its tab stays, and shows why
    /// (`blockSaveOnDraftConflict`).
    pub fn save_blocked(&mut self, path: &str) {
        let pane = self.closing.iter().rev().find(|closing| closing.path == path).map(|closing| closing.pane.clone());
        self.save_failed(path);
        if let Some(pane) = pane {
            if self.store.tree.fullscreen_pane_id.as_ref().is_some_and(|full| *full != pane) {
                self.step(Event::ClearFullscreenPane);
            }
            self.select(&pane, &store::editor_tab_id(path));
        }
    }

    /// Another project's tree is no change to the tabs that wait.
    pub(super) fn follows_closing(&self, event: &Event) -> bool {
        !self.closing.is_empty() && !matches!(event, Event::ActivateProject(..))
    }

    /// The panes that show the file of each tab that waits.
    pub(super) fn closing_panes(&self) -> Vec<Vec<String>> {
        self.closing.iter().map(|closing| self.panes_showing(&closing.path)).collect()
    }

    fn panes_showing(&self, path: &str) -> Vec<String> {
        let id = store::editor_tab_id(path);
        let leaves = store::leaves(&self.store.tree.root).into_iter();
        leaves.filter(|leaf| leaf.tabs.iter().any(|tab| tab.id() == id)).map(|leaf| leaf.id.clone()).collect()
    }

    /// A tab that waits and went to another pane still closes there. One that is gone waits no
    /// more, so that a tab opened in its place stays.
    pub(super) fn follow_closing(&mut self, before: &[Vec<String>]) {
        let project = self.store.active_project_id.clone();
        for (mut closing, before) in std::mem::take(&mut self.closing).into_iter().zip(before) {
            if closing.project == project {
                let now = self.panes_showing(&closing.path);
                if !now.contains(&closing.pane) {
                    let Some(new) = now.into_iter().find(|pane| !before.contains(pane)) else { continue };
                    closing.pane = new;
                }
            }
            self.closing.push(closing);
        }
    }
}
