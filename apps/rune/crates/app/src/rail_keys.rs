//! Keyboard navigation of the rail's rows (`rail-keys.ts`, issue #2957). Up and Down move focus
//! between the rows the rail's lists drew (groups, projects, folders and project chats, on either
//! density), never onto Show more or a row's own controls, which stay Tab stops; Left and Right
//! fold and unfold groups, projects and folders, and Left on a chat goes to its project; on a
//! chat row, P pins or unpins and E archives (an archived row unarchives).

use rune::{Key, KeyEvent, Mods, Tx};

use crate::State;

/// What a key does on a rail row (`RailRowKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKey {
    Up,
    Down,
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
        Key::Up => Some(RowKey::Up),
        Key::Down => Some(RowKey::Down),
        Key::Left => Some(RowKey::Fold),
        Key::Right => Some(RowKey::Unfold),
        Key::Text(t) if t.eq_ignore_ascii_case("p") => Some(RowKey::Pin),
        Key::Text(t) if t.eq_ignore_ascii_case("e") => Some(RowKey::Archive),
        _ => None,
    }
}

/// The keys of the rows the rail's lists drew, top to bottom (React's `data-rail-row` elements
/// in document order). The lists' build writes them; a reused build leaves them as they were,
/// which is still what is on screen.
#[derive(Default)]
pub struct Rows(std::cell::RefCell<Vec<String>>);

impl Rows {
    /// The lists start drawing again.
    pub(crate) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The lists drew the row keyed `key` below the ones before it.
    pub(crate) fn drew(&self, key: String) {
        self.0.borrow_mut().push(key);
    }

    /// The rows drawn, top to bottom.
    #[cfg(test)]
    pub(crate) fn keys(&self) -> Vec<String> {
        self.0.borrow().clone()
    }

    /// The row `step` rows from `from`, if there is one.
    fn beside(&self, from: &str, step: isize) -> Option<String> {
        let rows = self.0.borrow();
        let at = rows.iter().position(|k| k == from)?;
        rows.get(at.checked_add_signed(step)?).cloned()
    }
}

/// Up or Down on the row keyed `from`: focus the row above or below (`moveRailFocus`); `false`
/// at either end of the list.
pub(crate) fn step(s: &State, from: &str, up: bool, tx: &mut Tx) -> bool {
    match s.rail.rows.beside(from, if up { -1 } else { 1 }) {
        Some(key) => {
            tx.focus(key, true);
            true
        }
        None => false,
    }
}

/// The keys of a project chat row of the rail (not the peek's) keyed `row`, on either density
/// (`RailProjectChatRow`'s `onKeyDown`). Up, Down and Left need no shared layout; P and E change
/// it, so they wait for it.
pub(crate) fn chat_row_key(s: &mut State, key: &KeyEvent, row: &str, project: &str, chat: &str, tx: &mut Tx) -> bool {
    let Some(row_key) = row_key(key) else { return false };
    match row_key {
        RowKey::Up | RowKey::Down => step(s, row, row_key == RowKey::Up, tx),
        // Its own project, however the rows above it are drawn.
        RowKey::Fold => {
            tx.focus(format!("project-item-{project}"), true);
            true
        }
        RowKey::Unfold => false,
        RowKey::Pin => match s.chat_arrange(project, chat) {
            Some(arrange) if !arrange.archived => {
                s.pin_chat(project, chat, !arrange.pinned);
                true
            }
            _ => false,
        },
        RowKey::Archive => {
            let Some(arrange) = s.chat_arrange(project, chat) else { return false };
            // The row leaves its list (to the shelf, or back from it), and focus would go with
            // it: hand it to the row below, else above, else the project (`focusRailNeighbour`).
            let neighbour = s.rail.rows.beside(row, 1).or_else(|| s.rail.rows.beside(row, -1));
            tx.focus(neighbour.unwrap_or_else(|| format!("project-item-{project}")), true);
            s.archive_chat(chat, !arrange.archived);
            true
        }
    }
}

#[cfg(test)]
#[path = "rail_keys_tests.rs"]
mod tests;
