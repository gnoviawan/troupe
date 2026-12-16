//! Keyboard navigation of the rail's rows (`rail-keys.ts`, issue #2957). Up and Down move focus
//! between the rows (the rail's lists are a `directional_focus` scope); Left and Right fold and
//! unfold groups, projects and folders, and Left on a chat goes to its project; on a chat row,
//! P pins or unpins and E archives (an archived row unarchives).

use rune::{Key, KeyEvent, Mods};

/// What a key does on a rail row (`RailRowKey`; Up and Down are the scope's own).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKey {
    Fold,
    Unfold,
    Pin,
    Archive,
}

/// The rail row action of a key with no modifier (`railRowKey`).
pub(crate) fn row_key(key: &KeyEvent) -> Option<RowKey> {
    if key.mods != Mods::default() {
        return None;
    }
    match &key.key {
        Key::Left => Some(RowKey::Fold),
        Key::Right => Some(RowKey::Unfold),
        Key::Text(t) if t.eq_ignore_ascii_case("p") => Some(RowKey::Pin),
        Key::Text(t) if t.eq_ignore_ascii_case("e") => Some(RowKey::Archive),
        _ => None,
    }
}

#[cfg(test)]
#[path = "rail_keys_tests.rs"]
mod tests;
