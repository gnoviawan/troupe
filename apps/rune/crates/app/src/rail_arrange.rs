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

fn layout_chats(chats: &[Cow<'_, Chat>]) -> Vec<sidebar_layout::Chat> {
    chats
        .iter()
        .map(|c| sidebar_layout::Chat { id: c.session_id.clone(), last_activity_at: c.last_activity_at })
        .collect()
}

/// `orderChatCards`: `chats` in the order the layout gives them (as they are without one).
pub(crate) fn order_chats<'a>(chats: Vec<Cow<'a, Chat>>, layout: Option<&Layout>, project_id: &str) -> Vec<Cow<'a, Chat>> {
    let Some(layout) = layout else { return chats };
    let order = sidebar_layout::ordered_chat_ids(layout, project_id, &layout_chats(&chats));
    let mut rest: Vec<Option<Cow<'a, Chat>>> = chats.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|id| rest.iter_mut().find(|c| c.as_ref().is_some_and(|c| c.session_id == *id)).and_then(Option::take))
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
    /// The project's chats as the rail lists them, for the arrange plans.
    fn arrange_chats(&self, project_id: &str) -> Option<(Layout, Vec<sidebar_layout::Chat>)> {
        let layout = self.session.sidebar.shown()?.clone();
        let project = self.session.projects.store.projects.iter().find(|p| p.id == project_id)?;
        let ix = crate::rail_live::RailIndex::new(self);
        let chats = layout_chats(&ix.project_chats(project));
        Some((layout, chats))
    }

    /// The arrange actions of a project chat, `None` without a shared layout.
    pub(crate) fn chat_arrange(&self, project_id: &str, chat_id: &str) -> Option<Arrange> {
        let (layout, chats) = self.arrange_chats(project_id)?;
        let entry = layout.chats.get(chat_id);
        Some(Arrange {
            pinned: entry.is_some_and(|e| e.pin_key.is_some()),
            placed: entry.is_some_and(|e| e.order_key.is_some()),
            can_move_up: sidebar_layout::plan_chat_move(&layout, project_id, &chats, chat_id, -1).is_some(),
            can_move_down: sidebar_layout::plan_chat_move(&layout, project_id, &chats, chat_id, 1).is_some(),
        })
    }

    pub(crate) fn pin_chat(&mut self, project_id: &str, chat_id: &str, pinned: bool) {
        let Some((layout, chats)) = self.arrange_chats(project_id) else { return };
        if let Some(op) = sidebar_layout::plan_chat_pin(&layout, project_id, &chats, chat_id, pinned) {
            log::info!("[rail] {} chat {chat_id}", if pinned { "pin" } else { "unpin" });
            self.sidebar_apply(op);
        }
    }

    pub(crate) fn move_chat(&mut self, project_id: &str, chat_id: &str, step: i64) {
        let Some((layout, chats)) = self.arrange_chats(project_id) else { return };
        if let Some(op) = sidebar_layout::plan_chat_move(&layout, project_id, &chats, chat_id, step) {
            log::info!("[rail] move chat {chat_id} {}", if step < 0 { "up" } else { "down" });
            self.sidebar_apply(op);
        }
    }

    pub(crate) fn reset_chat_position(&mut self, chat_id: &str) {
        log::info!("[rail] reset chat position {chat_id}");
        self.sidebar_apply(Op::ResetChatPosition { id: chat_id.to_owned() });
    }
}

#[cfg(test)]
#[path = "rail_arrange_tests.rs"]
mod tests;
