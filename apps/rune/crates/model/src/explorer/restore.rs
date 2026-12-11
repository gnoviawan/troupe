//! The open folders a project's workspace record keeps (`expandedDirs`): written from the
//! tree, opened again when the project shows (`restoreExpandedDirs`).

use super::{Effect, Explorer, is_within};

impl Explorer {
    /// Opens and lists each saved folder under the root. The root itself and folders outside
    /// it are skipped. Saved paths use `/`; a root spelled with `\` gets them in its spelling.
    pub fn restore_open(&mut self, dirs: &[String]) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(root) = self.root.clone() else { return fx };
        let back = root.contains('\\') && !root.contains('/');
        for dir in dirs {
            let dir = if back { dir.replace('/', "\\") } else { dir.clone() };
            if dir != root && is_within(&dir, &root) {
                self.expand(&dir, &mut fx);
            }
        }
        fx
    }

    /// The open folders as the record keeps them, with `/` separators.
    #[must_use]
    pub fn open_dirs(&self) -> Vec<String> {
        self.open.iter().map(|dir| dir.replace('\\', "/")).collect()
    }
}
