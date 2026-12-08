//! The Changes list (`GitChangeList.tsx` with `use-git-selection.ts`): the Staged and Changes
//! sections of the side panel, the phone sheet and the Git tab. A row click opens its diff and
//! updates the multi-selection (Shift extends from the anchor, Cmd/Ctrl toggles); a row's
//! stage, unstage or discard acts on the whole selection when the row is part of it. Each
//! surface keeps its own selection, as each React panel has its own `useGitSelection()`.

use std::rc::Rc;

use model::git::StatusDetail;
use model::git::selection::{ClickMods, Selection};
use rune::{El, Tx, col};
use theme::Tokens;
use ui::git::{self as parts, RowState};

use crate::State;

/// The side panel's (and the phone sheet's) selection key; a Git tab keys its own by tab id.
pub(crate) const PANEL: &str = "panel";

/// The selection key of the list in the Git tab `tab`, or of the side panel.
pub(crate) fn surface_of(tab: Option<&str>) -> String {
    tab.unwrap_or(PANEL).to_owned()
}

/// `filteredStatuses` split into staged and unstaged rows.
fn lists<'a>(s: &'a State, cwd: &str) -> (Vec<&'a StatusDetail>, Vec<&'a StatusDetail>) {
    let query = s.git.filter.text.to_lowercase();
    s.git
        .cache
        .statuses(cwd)
        .iter()
        .filter(|f| query.is_empty() || f.path.to_lowercase().contains(&query))
        .partition(|f| f.staged)
}

/// What a file row's press does: update the selection with the press's modifiers, then open
/// the diff tab (the side panel), show the diff in the phone sheet, or show it in the Git tab
/// `Some(id)`. The selected file always follows the row pressed last, as React's does; in
/// the side panel only a plain click opens the Diff tab. `section` is the section's rows in
/// order, one snapshot shared by every row of the section.
fn press_row(
    tab: Option<&str>,
    cwd: &str,
    path: String,
    staged: bool,
    section: Rc<[String]>,
) -> impl Fn(&mut State, &mut Tx) + 'static {
    let tab = tab.map(str::to_owned);
    let cwd = cwd.to_owned();
    move |s: &mut State, tx: &mut Tx| {
        let mods = tx.mods();
        let click = ClickMods {
            shift: mods.shift,
            toggle: mods.cmd || mods.ctrl,
        };
        s.git_click_row(
            &surface_of(tab.as_deref()),
            &cwd,
            &path,
            staged,
            &section,
            click,
        );
        match &tab {
            Some(id) => s.git_select_in_tab(id, cwd.clone(), path.clone(), staged),
            // `ChangesPanel`'s `onFileClick`: a Shift or Cmd/Ctrl click is a selection
            // gesture, so the file is selected without opening its Diff tab.
            None if (click.shift || click.toggle) && !s.overlays.is_open(crate::git::GIT_SHEET) => {
                s.git_step(model::git::Event::SetSelectedFile(Some(path.clone())));
                s.git.selected_staged = staged;
                s.git.selected_cwd = Some(cwd.clone());
            }
            None => s.git_open_diff(path.clone(), staged),
        }
    }
}

/// A file row's look on `surface`: active when its file, side and working copy are the ones
/// shown (a partly staged file has a row on each side, and only the side shown is lit), else
/// selected when it is part of that surface's multi-selection.
pub(crate) fn row_state(s: &State, surface: &str, cwd: &str, path: &str, staged: bool) -> RowState {
    let shown = s.git.selected_cwd.as_deref() == Some(cwd)
        && s.git.selected_staged == staged
        && s.git.cache.selected_file.as_deref() == Some(path);
    if shown {
        RowState::Active
    } else if s
        .git_selection(surface)
        .is_some_and(|sel| sel.contains(cwd, path, staged))
    {
        RowState::Selected
    } else {
        RowState::Idle
    }
}

impl State {
    pub(crate) fn git_selection(&self, surface: &str) -> Option<&Selection> {
        self.git.selections.get(surface)
    }

    /// `handleFileClick`'s selection half, on `surface`'s selection.
    pub(crate) fn git_click_row(
        &mut self,
        surface: &str,
        cwd: &str,
        path: &str,
        staged: bool,
        section: &[String],
        mods: ClickMods,
    ) {
        let selection = self.git.selections.entry(surface.to_owned()).or_default();
        selection.click(cwd, path, staged, section, mods);
        let count = selection.count(cwd, staged);
        if count > 1 {
            log::debug!("[git] changes selection: {count} rows");
        }
    }

    /// The selection count `surface`'s section header shows.
    fn git_selection_count(&self, surface: &str, cwd: &str, staged: bool) -> usize {
        self.git_selection(surface)
            .map_or(0, |sel| sel.count(cwd, staged))
    }

    /// `targetsFor` on `surface`, kept to the rows the section still has: after a write that
    /// landed only in part, the paths that left the section are not sent again. The whole
    /// section counts, not only the rows the filter shows, so a hidden selected row stays a
    /// target.
    pub(crate) fn git_targets(
        &self,
        surface: &str,
        cwd: &str,
        path: &str,
        staged: bool,
    ) -> Vec<String> {
        let targets = self.git_selection(surface).map_or_else(
            || vec![path.to_owned()],
            |sel| sel.targets_for(cwd, path, staged),
        );
        let statuses = self.git.cache.statuses(cwd);
        targets
            .into_iter()
            .filter(|t| t == path || statuses.iter().any(|f| f.staged == staged && &f.path == t))
            .collect()
    }

    /// `requestDiscard` from `surface`, whose selection clears once the discard lands.
    fn git_request_discard_in(&mut self, surface: &str, cwd: String, paths: Vec<String>) {
        self.git_request_discard(cwd, paths);
        if self.overlays.is_open(crate::git::DISCARD_CONFIRM) {
            self.git.discard_surface = Some(surface.to_owned());
        }
    }
}

pub(crate) fn change_list(
    s: &State,
    t: &'static Tokens,
    cwd: &str,
    touch: bool,
    tab: Option<&str>,
) -> El {
    let (staged, unstaged) = lists(s, cwd);
    let busy = s.git.busy();
    let surface = surface_of(tab);
    let active = |path: &str, staged: bool| row_state(s, &surface, cwd, path, staged);
    let size = if touch { 16.0 } else { 13.0 };
    // The Git tab's rows keep keys of their own beside the side panel's.
    let kp = if tab.is_some() { "git-tab-" } else { "git-" };
    let mut list = col()
        .key(format!("{kp}change-list"))
        .w_full()
        .px(8.0)
        .pb(8.0)
        .gap(8.0);
    if !staged.is_empty() {
        let all: Rc<[String]> = staged.iter().map(|f| f.path.clone()).collect();
        let unstage_all = parts::action(t, "Minus", "Unstage all changes", 13.0, busy, false)
            .key(format!("{kp}unstage-all"))
            .on_press({
                let (cwd, all, surface) = (cwd.to_owned(), all.clone(), surface.clone());
                move |s: &mut State| {
                    s.git_index(false, cwd.clone(), all.to_vec(), Some(surface.clone()))
                }
            });
        let header = parts::section_header(
            t,
            "Staged",
            staged.len(),
            s.git_selection_count(&surface, cwd, true),
            vec![unstage_all],
        );
        let mut section = col().w_full().child(header);
        for file in &staged {
            let path = file.path.clone();
            let unstage = parts::action(t, "Minus", "Unstage changes", size, busy, false)
                .key(format!("{kp}unstage-{path}"))
                .on_press({
                    let (cwd, path, surface) = (cwd.to_owned(), path.clone(), surface.clone());
                    move |s: &mut State| {
                        s.git_index(
                            false,
                            cwd.clone(),
                            s.git_targets(&surface, &cwd, &path, true),
                            Some(surface.clone()),
                        )
                    }
                });
            let state = active(&path, true);
            section = section.child(
                parts::file_row(t, &file.path, &file.status, state, touch, vec![unstage])
                    .key(format!("{kp}staged-{path}"))
                    .on_press_tx(press_row(tab, cwd, path, true, all.clone())),
            );
        }
        list = list.child(section);
    }
    let mut actions = Vec::new();
    let all: Rc<[String]> = unstaged.iter().map(|f| f.path.clone()).collect();
    if !unstaged.is_empty() {
        let (discard, stage) = (all.clone(), all.clone());
        actions.push(
            parts::action(t, "RotateCcw", "Discard all changes", 13.0, busy, true)
                .key(format!("{kp}discard-all"))
                .on_press({
                    let (cwd, surface) = (cwd.to_owned(), surface.clone());
                    move |s: &mut State| {
                        s.git_request_discard_in(&surface, cwd.clone(), discard.to_vec())
                    }
                }),
        );
        actions.push(
            parts::action(t, "Plus", "Stage all changes", 13.0, busy, false)
                .key(format!("{kp}stage-all"))
                .on_press({
                    let (cwd, surface) = (cwd.to_owned(), surface.clone());
                    move |s: &mut State| {
                        s.git_index(true, cwd.clone(), stage.to_vec(), Some(surface.clone()))
                    }
                }),
        );
    }
    let header = parts::section_header(
        t,
        "Changes",
        unstaged.len(),
        s.git_selection_count(&surface, cwd, false),
        actions,
    );
    let mut section = col().w_full().child(header);
    if unstaged.is_empty() {
        let error = s.git.cache.errors(cwd).status;
        section = section.child(parts::empty_changes(t, error.as_deref()));
    }
    for file in &unstaged {
        let path = file.path.clone();
        let discard = parts::action(t, "RotateCcw", "Discard changes", size, busy, true)
            .key(format!("{kp}discard-{path}"))
            .on_press({
                let (cwd, path, surface) = (cwd.to_owned(), path.clone(), surface.clone());
                move |s: &mut State| {
                    let targets = s.git_targets(&surface, &cwd, &path, false);
                    s.git_request_discard_in(&surface, cwd.clone(), targets)
                }
            });
        let stage = parts::action(t, "Plus", "Stage changes", size, busy, false)
            .key(format!("{kp}stage-{path}"))
            .on_press({
                let (cwd, path, surface) = (cwd.to_owned(), path.clone(), surface.clone());
                move |s: &mut State| {
                    s.git_index(
                        true,
                        cwd.clone(),
                        s.git_targets(&surface, &cwd, &path, false),
                        Some(surface.clone()),
                    )
                }
            });
        let state = active(&path, false);
        section = section.child(
            parts::file_row(
                t,
                &file.path,
                &file.status,
                state,
                touch,
                vec![discard, stage],
            )
            .key(format!("{kp}unstaged-{path}"))
            .on_press_tx(press_row(tab, cwd, path, false, all.clone())),
        );
    }
    list.child(section)
}
