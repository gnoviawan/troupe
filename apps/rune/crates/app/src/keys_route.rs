//! Where some workspace shortcuts land (`use-workspace-keyboard.ts`): Save file saves the
//! active canvas or editor file from any focus, the zoom keys zoom the active Browser tab's
//! page, Cmd/Ctrl+1–9 switch projects, and Terminal Search acts only in a focused terminal.

use model::workspace::Tab;
use rune::{KeyEvent, Tx};

use crate::State;

impl State {
    /// The active pane's active tab.
    fn active_workspace_tab(&self) -> Option<Tab> {
        let pane = &self.session.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.session.workspace.root()).into_iter().find(|l| &l.id == pane)?;
        leaf.tabs.iter().find(|t| Some(t.id()) == leaf.active_tab_id.as_deref()).cloned()
    }

    /// `handleSaveShortcut`: the active canvas, else the active editor tab's file, else the
    /// file the keyboard was last in. Nothing open, nothing saved.
    pub(crate) fn save_file_shortcut(&mut self) {
        if self.save_active_canvas() {
            return;
        }
        let path = match self.active_workspace_tab() {
            Some(Tab::Editor { file_path, .. }) => Some(file_path),
            _ => self.session.editors.focused.clone(),
        };
        let Some(path) = path.filter(|p| self.session.editors.docs.docs.contains_key(p)) else {
            log::info!("[keys] save file: no canvas or editor file is active");
            return;
        };
        log::info!("[keys] save file from the shortcut");
        self.session.editors.save(&path);
        self.run_editor_effects();
    }

    /// Hands the editors the Save file binding when it changed, so a buffer with focus saves
    /// on a custom binding too, before its own keys see it.
    pub(crate) fn refresh_save_shortcut(&mut self) {
        let platform = self.shortcuts.platform;
        let binding = self.shortcuts.shortcuts.get("saveFile").map(|s| s.active_key().to_owned()).unwrap_or_default();
        if self.session.editors.save_shortcut.as_ref().is_some_and(|s| s.binding == binding) {
            return;
        }
        let key = binding.clone();
        let matches = move |ev: &KeyEvent| !key.is_empty() && crate::keys::chord(ev, platform).is_some_and(|c| model::shortcuts::matches_shortcut(&c, &key, platform));
        self.session.editors.save_shortcut = Some(ui::editor::SaveShortcut { binding, matches: std::rc::Rc::new(matches) });
    }

    /// `browserZoomTarget`: the active Browser tab while the workspace shows (no SSH
    /// workspace, no agent launcher) and focus is neither in an editor nor in a text field
    /// (React's `isInInput`), where the zoom keys zoom the whole UI instead.
    fn browser_zoom_target(&self, tx: &Tx) -> Option<String> {
        if matches!(self.route, crate::Route::ThreadWindow(_))
            || self.ssh.model.workspace_open
            || self.session.workspace.tree().agent_launcher_pane_id.is_some()
            || tx.text_focused()
            || tx.focused().is_some_and(|k| k.starts_with("editor-"))
        {
            return None;
        }
        match self.active_workspace_tab()? {
            Tab::Browser { browser_tab_id, .. } => Some(browser_tab_id),
            _ => None,
        }
    }

    /// Zoom in, out or reset: the active Browser tab's page zoom, else the whole UI's.
    pub(crate) fn zoom_shortcut(&mut self, id: &str, tx: &Tx) {
        if let Some(tab) = self.browser_zoom_target(tx) {
            log::info!("[keys] {id} zooms the browser page");
            match id {
                "zoomIn" => self.browser_step_zoom(&tab, true),
                "zoomOut" => self.browser_step_zoom(&tab, false),
                _ => self.browser_reset_zoom(&tab),
            }
            return;
        }
        let zoom = match id {
            "zoomIn" => self.zoom.zoom_in(),
            "zoomOut" => self.zoom.zoom_out(),
            _ => ui::Zoom::DEFAULT,
        };
        self.set_zoom(zoom);
    }

    /// Terminal Search opens the find bar of the terminal that holds focus; elsewhere the key
    /// does nothing, as React's pane-level handler only hears it in a terminal.
    pub(crate) fn terminal_search_shortcut(&mut self, tx: &mut Tx) {
        let in_terminal = tx.focused().is_some_and(|k| k.starts_with("terminal-surface-") || k.starts_with("terminal-find-"));
        if !in_terminal || !self.open_terminal_find(tx) {
            log::info!("[keys] terminal search: no terminal has focus");
        }
    }
}

/// Cmd/Ctrl+Shift+1 opens Code and Cmd/Ctrl+Shift+2 opens Crew. Ctrl/Cmd+1–9 without Shift
/// still pick projects. True when the key was one of the two workspace chords.
pub(crate) fn workspace_digit(s: &mut State, key: &KeyEvent) -> bool {
    let Some(chord) = crate::keys::chord(key, s.shortcuts.platform) else { return false };
    let digit = chord.key.parse::<usize>().ok().filter(|d| (*d == 1 || *d == 2) && chord.key.len() == 1);
    let Some(digit) = digit.filter(|_| (chord.ctrl_key || chord.meta_key) && chord.shift_key && !chord.alt_key) else {
        return false;
    };
    let mode = if digit == 1 { model::crew::WorkspaceMode::Code } else { model::crew::WorkspaceMode::Crew };
    log::info!("[keys] workspace {digit} from the keyboard");
    s.switch_workspace(mode);
    true
}

/// Cmd/Ctrl+1–9 (no Shift or Alt) selects the project at that place in the list; true when
/// the key was one, whether or not a project is there.
pub(crate) fn project_digit(s: &mut State, key: &KeyEvent) -> bool {
    let Some(chord) = crate::keys::chord(key, s.shortcuts.platform) else { return false };
    let digit = chord.key.parse::<usize>().ok().filter(|d| (1..=9).contains(d) && chord.key.len() == 1);
    let Some(digit) = digit.filter(|_| (chord.ctrl_key || chord.meta_key) && !chord.shift_key && !chord.alt_key) else {
        return false;
    };
    if let Some(id) = s.session.projects.store.projects.get(digit - 1).map(|p| p.id.clone()) {
        log::info!("[keys] project {digit} selected from the keyboard");
        s.select_project(&id);
    }
    true
}

#[cfg(test)]
#[path = "keys_route_tests.rs"]
mod tests;
