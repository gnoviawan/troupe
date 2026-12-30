//! The editor's keymap: CodeMirror's `defaultKeymap`, `historyKeymap` and `indentWithTab`, Mod-s
//! to save, and the find keys (`editorFindKeymap`: Mod-f, Mod-h (Mod-Alt-f on macOS), Ctrl-g,
//! Mod-Alt-g, F3 and Mod-g), as `use-codemirror.ts` stacks them. `Mod` is Ctrl off macOS and Cmd on it.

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
        if let Some(command) = alt_command(path, key) {
            self.apply(path, command);
            return Outcome::Handled;
        }
        if let Some(c) = command_char(key) {
            if let Some(command) = chord_command(path, c, m) {
                self.apply(path, command);
                return Outcome::Handled;
            }
            return self.chord(path, c, m);
        }
        let command = match &key.key {
            // Alt alone off macOS never types, as in a browser: Alt+, reaches the window's
            // Settings shortcut instead of putting a comma in the buffer.
            Key::Text(_) if key.is_command_chord() => return Outcome::Ignored,
            Key::Text(t) if !(m.cmd || m.ctrl) => Command::Insert(t.clone()),
            // Mod-Enter is `insertBlankLine`; Shift-Enter and Enter keep the line's indent.
            Key::Enter if (m.cmd || m.ctrl) && !m.alt => Command::InsertBlankLine,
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
            // Mod-Alt-f is replace on macOS (`editorFindKeymap`'s `mac` binding for Mod-h).
            ('f', _) if !(cfg!(target_os = "macos") && m.alt) => {
                self.open_find(path, false);
                return Outcome::Focus(super::Field::Query);
            }
            ('f' | 'h', _) => {
                self.open_find(path, true);
                let replace = self.docs.docs.get(path).is_some_and(|d| !d.read_only());
                return Outcome::Focus(if replace { super::Field::Replace } else { super::Field::Query });
            }
            // Mod-g finds the next match on macOS (Cmd); Ctrl-g and Mod-Alt-g are go to line.
            ('g', false) if cfg!(target_os = "macos") && m.cmd && !m.ctrl && !m.alt => self.find_step(path, true),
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

    /// Whether the input method's text goes to the last focused editor: its surface has the
    /// keyboard (`focused` is the element that does), or a composition began in it and must end there.
    #[must_use]
    pub fn takes_ime(&self, focused: Option<&str>) -> bool {
        self.focused.as_deref().is_some_and(|path| {
            focused == Some(super::surface_key(path).as_str()) || self.panes.get(path).is_some_and(|pane| pane.preedit.is_some())
        })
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

/// The Alt bindings of `defaultKeymap`: Alt-Up and Alt-Down move the lines, with Shift copy
/// them, Alt-l selects the line, Shift-Alt-a toggles a block comment. Option types text on
/// macOS, so only the arrows work there (Ctrl-l selects the line, see [`chord_command`]).
fn alt_command(path: &str, key: &KeyEvent) -> Option<Command> {
    let m = key.mods;
    if !m.alt || m.cmd || m.ctrl {
        return None;
    }
    match &key.key {
        Key::Up | Key::Down => {
            let down = key.key == Key::Down;
            Some(if m.shift { Command::CopyLines { down } } else { Command::MoveLines { down } })
        }
        Key::Text(t) if !cfg!(target_os = "macos") && !m.logo => match (t.as_str(), m.shift) {
            ("l", false) => Some(Command::SelectLine),
            ("a" | "A", true) => Some(Command::ToggleBlockComment(troupe_editor::highlight::language_for_path(path))),
            _ => None,
        },
        _ => None,
    }
}

/// The Mod bindings of `defaultKeymap` the buffer runs itself: Mod-/ toggles the line comment,
/// Mod-[ and Mod-] indent less and more, Shift-Mod-k deletes the line, Mod-Alt-\\ auto-indents the selection, Shift-Mod-\ jumps to the
/// matching bracket, and Ctrl-l selects the line on macOS. `Mod` is the chord's `cmd`.
fn chord_command(path: &str, c: char, m: rune::Mods) -> Option<Command> {
    match (c, m.shift, m.alt) {
        ('/', false, false) => Some(Command::ToggleComment(troupe_editor::highlight::language_for_path(path))),
        ('[', false, false) => Some(Command::Outdent),
        (']', false, false) => Some(Command::Indent),
        ('k', true, false) => Some(Command::DeleteLines),
        ('\\', false, true) => Some(Command::IndentSelection(troupe_editor::highlight::language_for_path(path))),
        ('\\' | '|', true, false) => {
            let lang = troupe_editor::highlight::bracket_language(path);
            Some(Command::MatchBracket(troupe_editor::matching::Lex::for_language(lang)))
        }
        ('l', false, false) if cfg!(target_os = "macos") && m.ctrl && !m.cmd => Some(Command::SelectLine),
        _ => None,
    }
}

fn moving(motion: Motion, extend: bool) -> Command {
    Command::Move { motion, extend }
}

/// The letter of a Mod chord (`Key::Command`, or a typed letter with Ctrl held).
fn command_char(key: &KeyEvent) -> Option<char> {
    match &key.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) if key.mods.cmd || key.mods.ctrl => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}
