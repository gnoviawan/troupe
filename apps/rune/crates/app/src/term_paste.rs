//! Pasting into a terminal on a page opened over plain HTTP (a bare IP on the LAN). There the
//! browser has no `navigator.clipboard`, so Ctrl+V can't read the clipboard. As in React, the
//! key is left to the browser instead, whose paste event carries the text
//! (`term_paste_web`). This holds what needs no browser.

use crate::State;

/// The key of the element that holds terminal `id`'s keyboard focus, without the id.
const SURFACE: &str = "terminal-surface-";

/// A key press as the browser names it.
#[derive(Clone, Copy, Debug, Default)]
pub struct WebKey<'a> {
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Whether the browser pastes on `key`: ⌘V on macOS, Ctrl+V and Shift+Insert elsewhere, as
/// `ui::terminal::keys::clip` takes them. Ctrl+V on macOS is the program's. A shortcut can hold
/// the V key, without and with Shift (`held`): then Rune gets it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn pastes(key: WebKey, mac: bool, held: [bool; 2]) -> bool {
    if key.alt || (key.key.eq_ignore_ascii_case("v") && held[usize::from(key.shift)]) {
        return false;
    }
    match key.key {
        "v" | "V" if mac => key.meta && !key.ctrl,
        "v" | "V" => key.ctrl && !key.meta,
        "Insert" => !mac && key.shift && !key.ctrl && !key.meta,
        _ => false,
    }
}

/// The terminal that has the keyboard, by the focused element's `key`.
pub fn focused_terminal(key: Option<&str>) -> Option<&str> {
    key.and_then(|key| key.strip_prefix(SURFACE))
}

impl State {
    /// Whether a shortcut holds the paste key, without and with Shift: then the key is the
    /// shortcut's, in a terminal too. (No shortcut can hold Insert.)
    pub(crate) fn paste_keys_held(&self) -> [bool; 2] {
        let mac = self.shortcuts.platform.mac;
        [false, true].map(|shift| {
            let mods = rune::Mods { cmd: true, ctrl: !mac, logo: mac, shift, ..rune::Mods::default() };
            let key = rune::KeyEvent { key: rune::Key::Command('v'), mods };
            crate::keys::chord(&key, self.shortcuts.platform).is_some_and(|chord| model::shortcuts::find_match(&self.shortcuts, &chord).is_some())
        })
    }

    /// Each poll: tells the page which terminal a paste is for, and pastes what the browser
    /// handed over since the last one. True when something was pasted.
    pub(crate) fn terminal_paste_tick(&mut self, focused: Option<&str>) -> bool {
        #[cfg(target_arch = "wasm32")]
        let pasted = {
            crate::term_paste_web::set_target(focused_terminal(focused), self.paste_keys_held());
            crate::term_paste_web::take()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let pasted: Vec<(String, String)> = {
            let _ = focused_terminal(focused);
            Vec::new()
        };
        self.paste_into_terminals(pasted)
    }

    /// Pastes each text into its terminal, as Ctrl+V does.
    pub(crate) fn paste_into_terminals(&mut self, pasted: Vec<(String, String)>) -> bool {
        for (id, text) in &pasted {
            self.terminal_paste(id, text);
        }
        !pasted.is_empty()
    }
}

#[cfg(test)]
#[path = "term_paste_tests.rs"]
mod tests;
