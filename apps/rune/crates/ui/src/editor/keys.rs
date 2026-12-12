//! The editor's keymap: CodeMirror's `defaultKeymap`, `historyKeymap` and `indentWithTab`, Mod-s
//! to save, and the find keys (`editorFindKeymap`: Mod-f, Mod-h, Ctrl-g, F3 and Mod-g), as
//! `use-codemirror.ts` stacks them. `Mod` is Ctrl off macOS and Cmd on it.

use rune::{Ime, Key, KeyEvent};
use troupe_editor::{Command, Motion};

use super::Editors;

/// What a key did that needs the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not an editor key; it goes on to the window's shortcuts.
    Ignored,
    Handled,
    /// Mod-c or Mod-x: put this on the clipboard.
    Copy(String),
    /// Mod-v: read the clipboard and insert it.
    Paste,
    /// Find or go to line opened: focus this field.
    Focus(super::Field),
}

impl Editors {
    /// One key in `path`'s editor.
    pub fn key(&mut self, path: &str, key: &KeyEvent) -> Outcome {
        if self.is_save_shortcut(key) {
            self.save(path);
            return Outcome::Handled;
        }
        let m = key.mods;
        let word = m.cmd || m.ctrl || m.alt;
        let page = self.panes.get(path).map_or(20, |p| p.page.max(1));
        if let Some(c) = command_char(key) {
            return self.chord(path, c, m);
        }
        let command = match &key.key {
            // Alt alone off macOS never types, as in a browser: Alt+, reaches the window's
            // Settings shortcut instead of putting a comma in the buffer.
            Key::Text(_) if key.is_command_chord() => return Outcome::Ignored,
            Key::Text(t) if !(m.cmd || m.ctrl) => Command::Insert(t.clone()),
            Key::Enter => Command::Newline,
            Key::Backspace if word => Command::DeleteWordBackward,
            Key::Backspace => Command::Backspace,
            Key::Delete if word => Command::DeleteWordForward,
            Key::Delete => Command::Delete,
            Key::Tab if m.shift => Command::Outdent,
            Key::Tab => Command::Indent,
            Key::Left => moving(if word { Motion::WordLeft } else { Motion::Left }, m.shift),
            Key::Right => moving(if word { Motion::WordRight } else { Motion::Right }, m.shift),
            Key::Up => moving(Motion::Up, m.shift),
            Key::Down => moving(Motion::Down, m.shift),
            Key::Home if m.cmd || m.ctrl => moving(Motion::DocStart, m.shift),
            Key::End if m.cmd || m.ctrl => moving(Motion::DocEnd, m.shift),
            Key::Home => moving(Motion::LineStart, m.shift),
            Key::End => moving(Motion::LineEnd, m.shift),
            Key::PageUp => moving(Motion::PageUp(page), m.shift),
            Key::PageDown => moving(Motion::PageDown(page), m.shift),
            Key::Function(3) => {
                self.find_step(path, !m.shift);
                return Outcome::Handled;
            }
            Key::Escape => {
                let open = self.panes.get(path).is_some_and(|p| p.find.is_some() || p.goto.is_some());
                if !open {
                    return Outcome::Ignored;
                }
                self.close_find(path);
                return Outcome::Handled;
            }
            _ => return Outcome::Ignored,
        };
        self.apply(path, command);
        Outcome::Handled
    }

    /// A key in `path`'s find, replace or go-to-line field: the find and save chords still reach
    /// the editor (`editorFindKeymap` binds them on the panel too); other keys are the field's.
    pub fn field_chord(&mut self, path: &str, key: &KeyEvent) -> Outcome {
        if self.is_save_shortcut(key) {
            self.save(path);
            return Outcome::Handled;
        }
        match command_char(key) {
            Some(c @ ('f' | 'h' | 'g' | 's')) => self.chord(path, c, key.mods),
            _ => Outcome::Ignored,
        }
    }

    fn is_save_shortcut(&self, key: &KeyEvent) -> bool {
        self.save_shortcut.as_ref().is_some_and(|s| (s.matches)(key))
    }

    fn chord(&mut self, path: &str, c: char, m: rune::Mods) -> Outcome {
        match (c, m.shift) {
            ('a', _) => {
                self.apply(path, Command::SelectAll);
            }
            ('z', false) => {
                self.apply(path, Command::Undo);
            }
            ('z', true) | ('y', false) => {
                self.apply(path, Command::Redo);
            }
            ('s', _) => self.save(path),
            ('f', _) => {
                self.open_find(path, false);
                return Outcome::Focus(super::Field::Query);
            }
            ('h', _) => {
                self.open_find(path, true);
                let replace = self.docs.docs.get(path).is_some_and(|d| !d.read_only());
                return Outcome::Focus(if replace { super::Field::Replace } else { super::Field::Query });
            }
            // Mod-g finds the next match on macOS (Cmd); Ctrl-g is go to line everywhere.
            ('g', false) if cfg!(target_os = "macos") && m.cmd && !m.ctrl => self.find_step(path, true),
            ('g', _) => {
                self.open_goto(path);
                return Outcome::Focus(super::Field::GoTo);
            }
            ('c' | 'x', _) => {
                let Some(doc) = self.docs.docs.get(path) else { return Outcome::Ignored };
                let range = doc.editor.selection().range();
                if range.is_empty() {
                    return Outcome::Handled;
                }
                let text = doc.editor.rope().slice(range).to_string();
                if c == 'x' {
                    self.apply(path, Command::Insert(String::new()));
                }
                return Outcome::Copy(text);
            }
            ('v', _) => return Outcome::Paste,
            _ => return Outcome::Ignored,
        }
        Outcome::Handled
    }

    /// An input method event for the focused editor. Returns whether it was used.
    pub fn ime(&mut self, ime: &Ime) -> bool {
        let Some(path) = self.focused.clone() else {
            return false;
        };
        match ime {
            Ime::Preedit(text, ..) => {
                if let Some(pane) = self.panes.get_mut(&path) {
                    pane.preedit = (!text.is_empty()).then(|| text.clone());
                }
                true
            }
            Ime::Commit(text) => {
                if let Some(pane) = self.panes.get_mut(&path) {
                    pane.preedit = None;
                }
                self.apply(&path, Command::Insert(text.clone()));
                true
            }
            _ => false,
        }
    }
}

fn moving(motion: Motion, extend: bool) -> Command {
    Command::Move { motion, extend }
}

/// The letter of a Mod chord (`Key::Command`, or a typed letter with Ctrl held). None with Alt
/// held too: CodeMirror binds no Mod-Alt letter, and a browser on Windows reports AltGr as
/// Ctrl+Alt, so AltGr+A (`ą` on a Polish layout) must not select all (#2785).
fn command_char(key: &KeyEvent) -> Option<char> {
    if key.mods.alt {
        return None;
    }
    match &key.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) if key.mods.cmd || key.mods.ctrl => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}
