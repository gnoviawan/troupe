//! The editor's keys. `AutomationEditor.tsx:274-283`: Mod+Z undoes, Shift+Mod+Z and Mod+Y
//! redo, and Alt makes the chord someone else's. `AutomationFlow.tsx:452-462`: Delete and
//! Backspace remove the selection, and Escape drops an edge being drawn; Escape also closes
//! the add menu, as its popover does. Keys typed into a field stay the field's (Rune's
//! `on_key` never sees them).

use rune::{Key, KeyEvent};

use crate::State;

impl State {
    /// A key while the editor or a control in it has focus; true when it was the editor's.
    pub(crate) fn automation_editor_key(&mut self, key: &KeyEvent) -> bool {
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return false;
        };
        match &key.key {
            Key::Command(c) if !key.mods.alt => match (c.to_ascii_lowercase(), key.mods.shift) {
                ('z', false) => self.automation_undo(),
                ('z', true) | ('y', _) => self.automation_redo(),
                _ => return false,
            },
            Key::Delete | Key::Backspace => self.automation_delete_selected(),
            Key::Escape if editor.adding.is_some() => self.automation_close_add(),
            Key::Escape => return editor.flow.cancel_connect(),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
#[path = "canvas_keys_tests.rs"]
mod tests;
