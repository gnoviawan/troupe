//! What a member's own chat is told of the member's work in its other chats.
//! The prompt service asks for it with the turn of the chat claimed, so two
//! turns are never told the same.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use troupe_protocol::ws::PromptKnows;

use super::{hire, now, RoomsEngine};
use crate::crew::rooms::{installed, text};

/// What goes with one turn of a member's own chat.
pub(crate) struct News {
    /// `None` when all there is belongs to groups that keep to themselves.
    pub(crate) knows: Option<PromptKnows>,
    engine: Arc<RoomsEngine>,
    chat: String,
    until: Option<i64>,
}

/// Up to where the last turn of each chat told the news, when it did not end by
/// itself. The turn that goes on after an account limit is the rest of it.
#[derive(Default)]
pub(super) struct CutOff(Mutex<HashMap<String, i64>>);

impl News {
    /// The turn is over and ended by itself, so the agent had it. After any other
    /// end the next one is told again rather than not at all.
    pub(crate) fn told(self) {
        let Some(until) = self.until else {
            return;
        };
        self.engine.cut_off.0.lock().remove(&self.chat);
        if let Err(error) = self.engine.store.set_told(&self.chat, until) {
            log::warn!("[crew-rooms] a chat is told of its member's other work again: {error}");
        }
    }

    /// The turn ended in another way. The next one is told again, unless it goes
    /// on after an account limit ([`news_of_cut_off`]).
    pub(crate) fn cut_off(self) {
        if let Some(until) = self.until {
            self.engine.cut_off.0.lock().insert(self.chat, until);
        }
    }
}

/// What to tell `chat`. `None` when there is nothing, or when it is not the
/// member's own chat.
pub(crate) fn news_for(chat: &str) -> Option<News> {
    installed()?.news_for(chat)
}

/// What the turn before told `chat`, for the one that goes on with it after an
/// account limit. It is not told again, and counts once this one ends well.
pub(crate) fn news_of_cut_off(chat: &str) -> Option<News> {
    let engine = installed()?;
    let until = engine.cut_off.0.lock().get(chat).copied()?;
    Some(News {
        knows: None,
        engine,
        chat: chat.to_string(),
        until: Some(until),
    })
}

impl RoomsEngine {
    fn news_for(self: &Arc<Self>, chat: &str) -> Option<News> {
        self.cut_off.0.lock().remove(chat);
        let id = self.crew.member_of_chat(chat)?;
        let crew = self.crew.state();
        let member = crew
            .member(id.as_str())
            .filter(|member| member.chat_id.as_deref() == Some(chat))?;
        let is_told = |group: Option<&str>| {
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
        if knows.is_none() && news.until.is_none() {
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
            until: news.until,
        })
    }
}
