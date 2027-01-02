//! Cards in chat replies: the setting that draws an agent's `openui` fences as cards, and what
//! the reader did in each one. Off until the reader turns it on; while off a fence is code.

use model::log_ids::redact_session_id;
use std::rc::Rc;

use model::acp::Event;
use rune::{El, Tx};
use serde_json::json;
use theme::Tokens;
use troupe_protocol::ws::written_by_ai;
use ui::markdown::{CardAsk, CardCall, CardEdit, CardHooks, CardPage, CardView, Hooks};
use ui::overlay::ToastKind;
use ui::settings::{card, described, switch_row};

use crate::State;
use crate::composer::Host;

/// The app setting; absent means off.
pub(crate) const SETTING: &str = "openUiCards";

/// Where a card stands. What comes of a press on it goes by this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CardIn {
    /// A reply of this chat.
    Chat(String),
    /// What `member` said in a group. They wrote it in `chat`, which is not open here.
    Group { group: String, member: String, chat: Option<String> },
    /// Words outside of any talk, such as a teammate's role.
    NoTalk,
}

impl CardIn {
    pub(crate) fn chat_or_none(session: Option<&str>) -> Self {
        session.map_or(CardIn::NoTalk, |id| CardIn::Chat(id.to_owned()))
    }

    /// The chat whose project, tools and files the card has.
    pub(crate) fn chat(&self) -> Option<&str> {
        match self {
            CardIn::Chat(id) => Some(id),
            CardIn::Group { chat, .. } => chat.as_deref(),
            CardIn::NoTalk => None,
        }
    }

    /// The key of what scrolls it.
    fn transcript(&self) -> Option<String> {
        match self {
            CardIn::Chat(id) => Some(format!("chat-transcript-{id}")),
            CardIn::Group { group, .. } => Some(ui::chat::scroll_key(&model::crew_rooms::scope(group))),
            CardIn::NoTalk => None,
        }
    }
}

/// The Markdown hooks of words that stand there.
pub(crate) fn words_hooks(s: &State, at: &CardIn) -> Hooks<State> {
    let of_chat = crate::chat_view::hooks(s, at.chat());
    let CardIn::Group { group, member, .. } = at else { return of_chat };
    let scope = Rc::from(format!("{}\n{group}\n{member}", of_chat.scope));
    Hooks { cards: hooks(s, at), scope, ..of_chat }
}

/// The hooks of the cards there, or None while the setting is off.
pub(crate) fn hooks(s: &State, at: &CardIn) -> Option<CardHooks<State>> {
    if !s.settings.bool(SETTING) {
        return None;
    }
    // Only cards the reader touched keep a view, so this copy stays small.
    let views = s.session.chat.card_views.clone();
    let pages = s.session.chat.card_pages.clone();
    let (wanted, reading, woken) = (s.session.chat.card_calls.wanted.clone(), at.clone(), s.waker.clone());
    let (dark, wake, shown_in) = (s.tokens().dark, s.waker.clone(), at.transcript());
    let (touched, asking) = (at.clone(), at.clone());
    Some(CardHooks {
        view: Rc::new(move |key: &str| views.get(key).cloned().unwrap_or_default()),
        card: Rc::new(move |s: &mut State, key: &str| s.touch_card(&touched, key)),
        ask: Rc::new(move |s: &mut State, ask: CardAsk, tx: &mut Tx| s.card_asked(&asking, ask, tx)),
        sends: s.card_sends(at),
        page: Rc::new(move |page: &CardPage| pages.face(page, dark, shown_in.as_deref(), wake.as_ref())),
        calls: Rc::new(move |calls: &[CardCall]| crate::card_calls::want(&wanted, &reading, calls, woken.as_ref())),
    })
}

/// The list, calendar, popover or dialog a card holds open, over the window.
pub(crate) fn layer(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(card) = s.session.chat.card_held.as_ref() else { return };
    if s.session.chat.card_views.get(&card.key).is_some_and(|view| view.over().is_some()) {
        ui::markdown::card_layer(t, &card.key, &words_hooks(s, &card.at), layer);
    }
}

/// The card the reader touched last, and where it stands. Only this one can hold a panel open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CardHeld {
    key: String,
    at: CardIn,
}

impl State {
    fn touch_card(&mut self, at: &CardIn, key: &str) -> &mut CardView {
        let chat = &mut self.session.chat;
        if chat.card_held.as_ref().is_none_or(|held| held.key != key) {
            let held = CardHeld { key: key.to_owned(), at: at.clone() };
            if let Some(before) = chat.card_held.replace(held)
                && let Some(view) = chat.card_views.get_mut(&before.key)
            {
                view.apply(CardEdit::Away);
            }
        }
        chat.card_views.entry(key.to_owned()).or_default()
    }

    /// Whether a card there can send words. Where it cannot, its buttons that would are off.
    fn card_sends(&self, at: &CardIn) -> bool {
        match at {
            CardIn::Chat(id) => {
                let chat = &self.session.chat;
                chat.loaded.contains(id) && !self.only_reads(id) && !chat.acp.is_older_chat(id) && !self.composer_locked(&Host::Chat(id.clone()))
            }
            CardIn::Group { group, member, .. } => self.group_takes_press(group, member),
            CardIn::NoTalk => false,
        }
    }

    pub(crate) fn card_asked(&mut self, at: &CardIn, ask: CardAsk, tx: &mut Tx) {
        match ask {
            CardAsk::OpenUrl(url) => self.request_link_open(&url),
            CardAsk::Call { call, allowed } => self.card_call(at.clone(), call, allowed),
            CardAsk::Copy(words) => {
                tx.copy(words);
                self.toasts.push(self.now, ToastKind::Success, "Copied", None);
            }
            CardAsk::Send(words) => {
                if let CardIn::Group { group, member, .. } = at {
                    self.press_in_group(group, member, words, tx);
                    return;
                }
                let Some(session) = at.chat().filter(|_| self.card_sends(at)) else {
                    log::warn!("[chat] a card's message was not sent: its chat takes none now");
                    self.toast_error("The message was not sent", "Open the chat and try again.");
                    return;
                };
                log::info!("[chat] a card sends a message to {session}", session = redact_session_id(&session));
                // A stopped chat resumes first, as for the composer's own send.
                self.start_auto_resume(session);
                self.reopen_for_send(session);
                // An AI drew the button and wrote what it says.
                self.acp_step(Event::SendPromptBlocks(session.to_owned(), vec![written_by_ai(&words)], None));
            }
        }
    }

    /// Each frame: cards' countdowns move, and a panel closes with the talk it was opened in.
    /// Returns whether a card changed, and when the next countdown moves.
    pub(crate) fn cards_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let is_gone = self.session.chat.card_held.as_ref().is_some_and(|held| match &held.at {
            CardIn::Chat(id) => !self.session.chat.drawn.borrow().contains(id),
            CardIn::Group { group, .. } => !self.groups_on_screen().contains(group),
            CardIn::NoTalk => false,
        });
        let chat = &mut self.session.chat;
        let mut changed = false;
        if is_gone
            && let Some(held) = &chat.card_held
            && let Some(view) = chat.card_views.get_mut(&held.key)
            && view.over().is_some()
        {
            view.apply(CardEdit::Away);
            changed = true;
        }
        let mut next: Option<f64> = None;
        for view in chat.card_views.values_mut() {
            let (moved, due) = view.tick(now);
            changed |= moved;
            next = next.into_iter().chain(due).reduce(f64::min);
        }
        (changed, next)
    }
}

/// Settings → Experimental's Chat group.
pub(crate) fn settings_group(s: &State, t: &'static Tokens) -> El {
    let on = s.settings.bool(SETTING);
    let row = switch_row(
        t,
        "openui-cards",
        "Cards in replies",
        "Draw an agent's openui code blocks as cards, tables and charts. New chats are told how to write them. While this is off, they show as code.",
        on,
        move |e| e.on_press(move |s: &mut State| s.set_setting(SETTING, json!(!on))),
    );
    described(t, "experimental-chat", "Chat", "Applies to the Rune client on every device.", vec![], vec![card(t, "experimental-chat-card", vec![row])])
}

#[cfg(test)]
#[path = "chat_cards_tests.rs"]
mod tests;
