//! The Markdown outline's shared settings, each file's outline state, and the actions on them
//! (`toc-settings-store`, `TocPanel`).

use std::collections::BTreeSet;

use super::{Editors, outline, outline_progress};

/// Table-of-contents settings shared by every Markdown editor, as the React
/// `toc-settings-store` shares them. Persistence is the app's shell settings' job; collapse
/// keys stay on the file's pane for the session.
#[derive(Clone, Debug)]
pub struct TocSettings {
    pub open: bool,
    pub width: f32,
    pub depth: u8,
}

impl Default for TocSettings {
    fn default() -> Self {
        Self { open: true, width: outline::DEFAULT_WIDTH, depth: 3 }
    }
}

/// One file's table-of-contents presentation state.
#[derive(Clone, Debug, Default)]
pub struct Toc {
    /// The scroll viewport's read progress, for the footer.
    pub progress: outline_progress::Progress,
    pub collapsed: BTreeSet<String>,
    pub resize_start: Option<f32>,
    pub strip_open: bool,
}

impl Editors {
    /// Toggles the Markdown outline for every editor, as the shared React setting does.
    pub fn toggle_toc(&mut self, _path: &str) {
        self.toc.open = !self.toc.open;
    }

    /// Sets the shared outline depth (`onMaxHeadingLevelChange`), H1 to H6.
    pub fn set_toc_depth(&mut self, level: u8) {
        self.toc.depth = level.clamp(1, 6);
    }

    /// Opens or closes `path`'s outline depth menu.
    pub fn toggle_toc_menu(&mut self, path: &str) {
        self.toc_menu = match self.toc_menu.as_deref() {
            Some(open) if open == path => None,
            _ => Some(path.to_owned()),
        };
    }

    pub fn close_toc_menu(&mut self) {
        self.toc_menu = None;
    }

    /// "Collapse all" and "Expand all": `path`'s outline collapses exactly `keys`.
    pub fn set_toc_collapsed(&mut self, path: &str, keys: impl IntoIterator<Item = String>) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.toc.collapsed = keys.into_iter().collect();
        }
    }

    pub fn toggle_toc_collapsed(&mut self, path: &str, key: &str) {
        if let Some(pane) = self.panes.get_mut(path)
            && !pane.toc.collapsed.remove(key)
        {
            pane.toc.collapsed.insert(key.to_owned());
        }
    }

    pub fn toggle_toc_strip(&mut self, path: &str) {
        if let Some(pane) = self.panes.get_mut(path) {
            pane.toc.strip_open = !pane.toc.strip_open;
        }
    }
}
