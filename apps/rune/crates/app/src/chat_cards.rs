//! Cards in chat replies: the setting that draws an agent's `openui` fences as cards, and what
//! the reader picked in each one. Off until the reader turns it on; while off a fence is code.

use std::rc::Rc;

use rune::El;
use serde_json::json;
use theme::Tokens;
use ui::markdown::{CardHooks, CardPick};
use ui::settings::{card, described, switch_row};

use crate::State;

/// The app setting; absent means off.
pub(crate) const SETTING: &str = "openUiCards";

/// The transcript's card hooks, or None while the setting is off.
pub(crate) fn hooks(s: &State) -> Option<CardHooks<State>> {
    if !s.settings.bool(SETTING) {
        return None;
    }
    // Only cards the reader touched keep a view, so this copy stays small.
    let views = s.session.chat.card_views.clone();
    Some(CardHooks {
        view: Rc::new(move |key: &str| views.get(key).cloned().unwrap_or_default()),
        pick: Rc::new(|s: &mut State, key: &str, pick: CardPick| s.session.chat.card_views.entry(key.to_owned()).or_default().apply(pick)),
    })
}

/// Settings → Experimental's Chat group.
pub(crate) fn settings_group(s: &State, t: &'static Tokens) -> El {
    let on = s.settings.bool(SETTING);
    let row = switch_row(
        t,
        "openui-cards",
        "Cards in replies",
        "Draw an agent's openui code blocks as cards, tables and charts. While this is off, they show as code.",
        on,
        move |e| e.on_press(move |s: &mut State| s.set_setting(SETTING, json!(!on))),
    );
    described(t, "experimental-chat", "Chat", "Applies to the Rune client on every device.", vec![], vec![card(t, "experimental-chat-card", vec![row])])
}

#[cfg(test)]
#[path = "chat_cards_tests.rs"]
mod tests;
