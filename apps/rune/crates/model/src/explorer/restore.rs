//! The open folders a project's workspace record keeps (`expandedDirs`): written from the
//! tree, opened again when the project shows (`restoreExpandedDirs`).

use super::{Effect, Explorer};

impl Explorer {
    /// Opens and lists exactly the saved folders under the root, closing any others
    /// (`setExpandedDirs`). The root itself and folders outside it are skipped. Saved paths use
    /// `/`; a root spelled with `\` gets them in its spelling.
    pub fn restore_open(&mut self, dirs: &[String]) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.open.clear();
        let Some(root) = self.root.clone() else { return fx };
        let back = root.contains('\\') && !root.contains('/');
        for dir in dirs {
            let dir = if back { dir.replace('/', "\\") } else { dir.clone() };
            if dir != root && below(&dir, &root) {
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

/// `dir` is inside `root`, a filesystem root (`/`, `C:\`) included.
fn below(dir: &str, root: &str) -> bool {
    let base = root.trim_end_matches(['/', '\\']);
    dir.strip_prefix(base).is_some_and(|rest| rest.starts_with(['/', '\\']) && rest.len() > 1)
}
