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

/// A stored folder as `root` spells it, when it is `root` or inside it: another client may have
/// written it with `/` on a `\\` host, or, where names fold their case (`fold`), in other
/// letters. None outside `root`, and for a path that climbs (`..`).
#[must_use]
pub fn in_spelling_of(root: &str, dir: &str, fold: bool) -> Option<String> {
    // On a host with `/` paths, a `\\` is part of a name.
    let posix = root.starts_with('/');
    let parts = |path: &str| -> Vec<String> { path.split(|c| c == '/' || (c == '\\' && !posix)).filter(|part| !part.is_empty()).map(str::to_owned).collect() };
    let (base, inside) = (parts(root), parts(dir));
    let same = |a: &String, b: &String| if fold { a.to_lowercase() == b.to_lowercase() } else { a == b };
    if inside.len() < base.len() || inside.iter().any(|part| part == "..") || !base.iter().zip(&inside).all(|(a, b)| same(a, b)) {
        return None;
    }
    let rest = &inside[base.len()..];
    if rest.is_empty() {
        return Some(root.to_owned());
    }
    let separator = if root.contains('\\') && !root.contains('/') { "\\" } else { "/" };
    Some(format!("{}{separator}{}", root.trim_end_matches(|c| c == '/' || (c == '\\' && !posix)), rest.join(separator)))
}
