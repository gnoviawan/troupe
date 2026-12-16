//! Pins and manual order of a project's chats (issue #2957), as `rail-chat-arrange.ts` does:
//! on the shared sidebar layout, the Pinned block first, then the rest by their manual place
//! or activity. Before the record is read, chats keep activity order and offer no pin or move.

use std::borrow::Cow;

use model::chats::Chat;
use model::sidebar_layout::{self, Op, Layout};

use crate::State;

/// What a chat row's menu and keys can do to its place (`ChatArrange`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrange {
    pub pinned: bool,
    /// A manual place among the unpinned chats (Reset position applies).
    pub placed: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
}

/// `layoutChatId`: the id a chat's shared layout entry is under. An agent switch folds the old
/// session into a row keyed by the new one (`absorbed`, oldest first), while the entry stays
/// under the id it was written for: the newest member that has an entry carries the chat's
/// place, and a chat with none uses its row id.
pub(crate) fn layout_chat_id<'c>(layout: &Layout, chat: &'c Chat) -> &'c str {
    chat.absorbed
        .iter()
        .chain([&chat.session_id])
        .rev()
        .find(|id| layout.chats.contains_key(*id))
        .unwrap_or(&chat.session_id)
}

fn layout_chats(layout: &Layout, chats: &[Cow<'_, Chat>]) -> Vec<sidebar_layout::Chat> {
    chats
        .iter()
        .map(|c| sidebar_layout::Chat { id: layout_chat_id(layout, c).to_owned(), last_activity_at: c.last_activity_at })
        .collect()
}

/// `orderChatCards`: `chats` in the order the layout gives them (as they are without one).
pub(crate) fn order_chats<'a>(chats: Vec<Cow<'a, Chat>>, layout: Option<&Layout>, project_id: &str) -> Vec<Cow<'a, Chat>> {
    let Some(layout) = layout else { return chats };
    let order = sidebar_layout::ordered_chat_ids(layout, project_id, &layout_chats(layout, &chats));
    let mut rest: Vec<Option<Cow<'a, Chat>>> = chats.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|id| {
            rest.iter_mut().find(|c| c.as_ref().is_some_and(|c| layout_chat_id(layout, c) == id)).and_then(Option::take)
        })
        .collect()
}

/// Alt+Up / Alt+Down on a chat row (`chatMoveKey`).
pub(crate) fn move_key(key: &rune::KeyEvent) -> Option<i64> {
    let alt_only = rune::Mods { alt: true, ..rune::Mods::default() };
    if key.mods != alt_only {
        return None;
    }
    match key.key {
        rune::Key::Up => Some(-1),
        rune::Key::Down => Some(1),
        _ => None,
    }
}

impl State {
    /// The project's chats as the rail lists them, for the arrange plans, and the id `chat_id`'s
    /// layout entry is under, so ops on a switched chat land where its place is kept.
    fn arrange_chats(&self, project_id: &str, chat_id: &str) -> Option<(Layout, Vec<sidebar_layout::Chat>, String)> {
        let layout = self.session.sidebar.shown()?.clone();
        let project = self.session.projects.store.projects.iter().find(|p| p.id == project_id)?;
        let ix = crate::rail_live::RailIndex::new(self);
        let rows = ix.project_chats(project);
        let id = rows.iter().find(|c| c.session_id == chat_id).map_or(chat_id, |c| layout_chat_id(&layout, c)).to_owned();
        let chats = layout_chats(&layout, &rows);
        Some((layout, chats, id))
    }

    /// The arrange actions of a project chat, `None` without a shared layout.
    pub(crate) fn chat_arrange(&self, project_id: &str, chat_id: &str) -> Option<Arrange> {
        let (layout, chats, id) = self.arrange_chats(project_id, chat_id)?;
        let entry = layout.chats.get(&id);
        // Whether the row can move comes from its place in its block; the plan is built when
        // it moves.
        let arrangement = sidebar_layout::layout_chats(&layout, project_id, &chats);
        let place = sidebar_layout::chat_move_blocks(&arrangement)
            .into_iter()
            .find_map(|rows| Some((rows.iter().position(|c| *c == id)?, rows.len())));
        Some(Arrange {
            pinned: entry.is_some_and(|e| e.pin_key.is_some()),
            placed: entry.is_some_and(|e| e.order_key.is_some()),
            can_move_up: place.is_some_and(|(at, _)| at > 0),
            can_move_down: place.is_some_and(|(at, len)| at + 1 < len),
        })
    }

    pub(crate) fn pin_chat(&mut self, project_id: &str, chat_id: &str, pinned: bool) {
        let Some((layout, chats, id)) = self.arrange_chats(project_id, chat_id) else { return };
        if let Some(op) = sidebar_layout::plan_chat_pin(&layout, project_id, &chats, &id, pinned) {
            log::info!("[rail] {} chat", if pinned { "pin" } else { "unpin" });
            self.sidebar_apply(op);
        }
    }

    pub(crate) fn move_chat(&mut self, project_id: &str, chat_id: &str, step: i64) {
        let Some((layout, chats, id)) = self.arrange_chats(project_id, chat_id) else { return };
        if let Some(op) = sidebar_layout::plan_chat_move(&layout, project_id, &chats, &id, step) {
            log::info!("[rail] move chat {}", if step < 0 { "up" } else { "down" });
            self.sidebar_apply(op);
        }
    }

    pub(crate) fn reset_chat_position(&mut self, project_id: &str, chat_id: &str) {
        let Some((_, _, id)) = self.arrange_chats(project_id, chat_id) else { return };
        log::info!("[rail] reset chat position");
        self.sidebar_apply(Op::ResetChatPosition { id });
    }
}

#[cfg(test)]
#[path = "rail_arrange_tests.rs"]
mod tests;
