//! `components/git/use-git-selection.ts`: the Changes list's multi-selection. A selection
//! lives in one section (staged or unstaged), since a partly staged file has a row in each
//! and the two sides are staged and unstaged apart. A plain click selects one row, Cmd/Ctrl
//! toggles a row, and Shift selects the run from the anchor (the last row clicked without
//! Shift). A row's action acts on the whole selection when the row is part of it.

/// The modifiers a row click was made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickMods {
    pub shift: bool,
    /// Cmd on macOS, Ctrl elsewhere (React reads `ctrlKey || metaKey`).
    pub toggle: bool,
}

/// The selected rows of one working copy's Changes list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// The working copy the selection was made in; another one's list reads it as empty.
    cwd: Option<String>,
    /// The selected paths in the order they were picked (`selectedPaths`, a JS `Set`).
    paths: Vec<String>,
    /// `selectionSection`: true for Staged, false for Changes, `None` with no selection.
    section: Option<bool>,
    /// `anchorPath`: the pivot of a Shift-click range.
    anchor: Option<String>,
}

impl Selection {
    /// `clearSelection`.
    pub fn clear(&mut self) {
        *self = Selection::default();
    }

    /// `handleFileClick`: `section_paths` are the clicked section's rows in list order.
    pub fn click(&mut self, cwd: &str, path: &str, staged: bool, section_paths: &[String], mods: ClickMods) {
        if self.cwd.as_deref() != Some(cwd) {
            self.clear();
            self.cwd = Some(cwd.to_owned());
        }
        let same_section = self.section == Some(staged);
        if mods.shift
            && same_section
            && let Some(anchor) = self.anchor.as_deref()
        {
            let a = section_paths.iter().position(|p| p == anchor);
            let b = section_paths.iter().position(|p| p == path);
            if let (Some(a), Some(b)) = (a, b) {
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                self.paths = section_paths[lo..=hi].to_vec();
                self.section = Some(staged);
            }
        } else if mods.toggle {
            let mut next = if same_section { std::mem::take(&mut self.paths) } else { Vec::new() };
            match next.iter().position(|p| p == path) {
                Some(at) => {
                    next.remove(at);
                }
                None => next.push(path.to_owned()),
            }
            self.section = (!next.is_empty()).then_some(staged);
            self.paths = next;
            self.anchor = Some(path.to_owned());
        } else {
            self.paths = vec![path.to_owned()];
            self.section = Some(staged);
            self.anchor = Some(path.to_owned());
        }
    }

    /// Whether `path`'s row in the `staged` section of `cwd` is selected.
    pub fn contains(&self, cwd: &str, path: &str, staged: bool) -> bool {
        self.in_section(cwd, staged) && self.paths.iter().any(|p| p == path)
    }

    /// `stagedSelectionCount` / `unstagedSelectionCount`: the section header's `N selected`.
    pub fn count(&self, cwd: &str, staged: bool) -> usize {
        if self.in_section(cwd, staged) { self.paths.len() } else { 0 }
    }

    /// `targetsFor`: the whole selection when `path` is part of it in its section, else the
    /// row alone.
    pub fn targets_for(&self, cwd: &str, path: &str, staged: bool) -> Vec<String> {
        if self.contains(cwd, path, staged) { self.paths.clone() } else { vec![path.to_owned()] }
    }

    fn in_section(&self, cwd: &str, staged: bool) -> bool {
        self.cwd.as_deref() == Some(cwd) && self.section == Some(staged)
    }
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
