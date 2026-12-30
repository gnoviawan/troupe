//! The editor's open-file limit. `editor-store.ts` `openFile` keeps at most 15 files open: a
//! 16th evicts the oldest clean one that is not the active file, and when every other file has
//! unsaved work it refuses with a "Too many open tabs" toast. The Rune tab is the file, so an
//! evicted file's tabs close with it, and a refused file gets no tab.

use ui::overlay::ToastKind;

use crate::State;

/// `EDITOR_TAB_LIMIT` (`editor-store.ts:144`).
pub(crate) const EDITOR_TAB_LIMIT: usize = 15;
/// The refusal's toast (`editor-store.ts:241`).
pub(crate) const TOO_MANY_TITLE: &str = "Too many open tabs";
pub(crate) const TOO_MANY_BODY: &str = "Close a tab or save your changes to open more files.";

impl State {
    /// Makes room for `path` before its tab opens. Returns false, with the toast, when every
    /// open file but the active one has unsaved work and `path` is not open already.
    pub(crate) fn admit_editor_file(&mut self, path: &str) -> bool {
        let files = &self.session.workspace.files;
        if files.get(path).is_some() || files.open.len() < EDITOR_TAB_LIMIT {
            return true;
        }
        let oldest = files
            .open
            .iter()
            .filter(|f| files.active.as_deref() != Some(f.file_path.as_str()))
            .filter(|f| match self.session.editors.docs.docs.get(&f.file_path) {
                Some(doc) => !doc.needs_attention(),
                None => !f.needs_attention(),
            })
            .map(|f| {
                let at = self.session.editors.docs.docs.get(&f.file_path).map_or(f.last_modified, |doc| doc.modified_at);
                (f.file_path.clone(), at)
            })
            .reduce(|best, next| if next.1 < best.1 { next } else { best });
        let Some((evicted, _)) = oldest else {
            log::warn!("[editor] {path} not opened: {EDITOR_TAB_LIMIT} files are open and each has unsaved work or is active");
            self.toasts.push(self.now, ToastKind::Warning, TOO_MANY_TITLE, Some(TOO_MANY_BODY));
            return false;
        };
        log::info!("[editor] the tab limit closed {evicted} to open {path}");
        // The same file may be open in more than one pane: each close takes one tab, and the
        // last closes the file.
        for _ in 0..EDITOR_TAB_LIMIT {
            if self.session.workspace.files.get(&evicted).is_none() {
                break;
            }
            self.session.workspace.close_deleted(&evicted);
        }
        self.session.workspace.files.close(&evicted);
        self.sync_editors();
        true
    }
}
