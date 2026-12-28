//! What a member's own chat is told of the member's work in its other chats.
//! The prompt service asks for it with the turn of the chat claimed, so two
//! turns are never told the same.

use std::sync::Arc;

use troupe_protocol::ws::PromptKnows;

use super::{hire, now, RoomsEngine, Turn};
use crate::crew::rooms::{installed, text};

/// What goes with one turn of a member's own chat.
#[derive(Clone)]
pub(crate) struct News {
    /// `None` when all there is belongs to groups that keep to themselves.
    pub(crate) knows: Option<PromptKnows>,
    engine: Arc<RoomsEngine>,
    chat: String,
    from: i64,
    until: i64,
}

impl News {
    /// The agent took the turn.
    pub(crate) fn told(&self) {
        self.mark(self.until);
    }

    /// The agent never got the turn after all.
    pub(crate) fn give_back(&self) {
        self.mark(self.from);
    }

    fn mark(&self, rev: i64) {
        if self.from == self.until {
            return;
        }
        if let Err(error) = self.engine.store.set_told(&self.chat, rev) {
            log::warn!("[crew-rooms] a chat is told of its member's other work again: {error}");
        }
    }
}

/// What to tell `chat`. `None` when there is nothing, or when it is not the
/// member's own chat.
pub(crate) fn news_for(chat: &str) -> Option<News> {
    installed()?.news_for(chat)
}

impl RoomsEngine {
    fn news_for(self: &Arc<Self>, chat: &str) -> Option<News> {
        let id = self.crew.member_of_chat(chat)?;
        let crew = self.crew.state();
        let member = crew
            .member(id.as_str())
            .filter(|member| member.chat_id.as_deref() == Some(chat))?;
        let is_told = |turn: &Turn| {
            let group = turn.group_id.as_deref();
            group.is_none_or(|id| crew.group(id).is_some_and(|group| !group.keeps_to_itself))
        };
        let at = now();
        let news = self
            .store
            .elsewhere(&member.id, hire(member), chat, at, is_told)
            .inspect_err(|error| {
                log::warn!("[crew-rooms] the other work of {id} could not be read: {error}");
            })
            .ok()?;
        let knows = text::elsewhere_block(&crew, &news, at);
        if knows.is_none() && news.from == news.until {
            return None;
        }
        log::info!(
            "[crew-rooms] {id} hears in its own chat of {} finished and {} open turns elsewhere",
            news.done.len(),
            news.now.len()
        );
        Some(News {
            knows,
            engine: Arc::clone(self),
            chat: chat.to_string(),
            from: news.from,
            until: news.until,
        })
    }
}
