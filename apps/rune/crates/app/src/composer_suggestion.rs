//! The agent's predicted next prompt in a chat's empty composer (`use-composer-prompt-suggestion.ts`,
//! `ComposerSuggestionHint`): the host's `prompt_suggestions` event holds one per chat
//! (`model::prompt_suggestion`), the field shows it as its placeholder with a "Tab to use
//! suggestion" caption, Tab fills the field with it and sends nothing, and Escape or typing
//! dismisses it.

use model::prompt_suggestion;
use rune::{El, Key, KeyEvent, Tx};
use troupe_protocol::ws::WsEvent;
use ui::composer::field;
use ui::settings::{card, described, switch_row};

use crate::State;
use crate::composer::Host;

const LOG: &str = "[composer-prompt-suggestion]";

impl State {
    /// One `prompt_suggestions` event: the chat's list replaces the one it held. Counts only in
    /// the log, never the text.
    pub(crate) fn prompt_suggestions_event(&mut self, event: &WsEvent) {
        let Some(update) = prompt_suggestion::parse(&event.payload) else {
            log::warn!("{LOG} unreadable prompt_suggestions event");
            return;
        };
        if !prompt_suggestion::enabled(&self.settings) {
            log::debug!("{LOG} dropped: suggestions are off in the settings");
            return;
        }
        let session = self.session.chat.acp.sessions.get(&update.session_id);
        if prompt_suggestion::apply(&mut self.session.composer.suggestions, &update, session) {
            // A new suggestion has not been seen yet; the next frame that draws it marks it.
            self.session.composer.suggestion_seen.borrow_mut().remove(&update.session_id);
            log::info!("{LOG} {} prompt suggestion(s) received", update.texts.len());
        }
    }

    /// The suggestion `host`'s composer offers: a chat's held one while the chat is idle, the
    /// field is empty and no history prompt is recalled.
    pub(crate) fn offered_suggestion(&self, host: &Host) -> Option<&str> {
        let Host::Chat(id) = host else { return None };
        if !prompt_suggestion::enabled(&self.settings) {
            return None;
        }
        let session = self.session.chat.acp.sessions.get(id);
        let text = prompt_suggestion::offered(self.session.composer.suggestions.get(id), session)?;
        let empty = self.draft(host).is_none_or(|d| d.edit.text.is_empty() && d.attachments.is_empty());
        (empty && self.history_position(host).is_none()).then_some(text)
    }

    /// The view drew `host`'s composer offering a suggestion (`shown`) or not. An edit to a
    /// field that showed one is typing into the empty composer, which dismisses it.
    pub(crate) fn note_suggestion_drawn(&self, host: &Host, shown: bool) {
        let Host::Chat(id) = host else { return };
        let mut drawn = self.session.composer.suggestion_drawn.borrow_mut();
        if shown {
            drawn.insert(id.clone());
            self.session.composer.suggestion_seen.borrow_mut().insert(id.clone());
        } else {
            drawn.remove(id);
        }
    }

    /// Typing into the empty field that showed the suggestion drops it: it predicted the next
    /// prompt, not this one. A recalled history prompt is not typing.
    pub(crate) fn suggestion_edited(&mut self, host: &Host) {
        let Host::Chat(id) = host else { return };
        if !self.session.composer.suggestion_drawn.borrow().contains(id) || self.history_position(host).is_some() {
            return;
        }
        if self.draft(host).is_some_and(|d| !d.edit.text.is_empty() || !d.attachments.is_empty()) {
            log::info!("{LOG} dismissed by typing");
            self.dismiss_suggestion(id);
        }
    }

    /// Each frame: a chat whose composer showed its suggestion (even if a recalled history prompt
    /// hides it now) and is no longer drawn anywhere
    /// (the user switched chats, closed the tab or left the workspace) drops it, so coming back
    /// does not offer a prediction the user already walked away from. A suggestion that arrives
    /// while its chat is not drawn waits: the user has not seen it yet.
    pub(crate) fn suggestion_left_tick(&mut self) {
        let left: Vec<String> = {
            let drawn = self.session.chat.drawn.borrow();
            self.session.composer.suggestion_seen.borrow().iter().filter(|id| !drawn.contains(*id)).cloned().collect()
        };
        for id in left {
            log::info!("{LOG} dropped: its chat was left");
            self.dismiss_suggestion(&id);
        }
    }

    fn dismiss_suggestion(&mut self, session_id: &str) {
        self.session.composer.suggestions.remove(session_id);
        self.session.composer.suggestion_drawn.borrow_mut().remove(session_id);
        self.session.composer.suggestion_seen.borrow_mut().remove(session_id);
    }

    /// Tab fills the empty field with the suggestion (caret at the end) and sends nothing;
    /// Escape dismisses it. An open menu keeps both keys: run this after the menu's keys.
    pub(crate) fn composer_suggestion_key(&mut self, host: &Host, key: &KeyEvent, tx: &mut Tx) -> bool {
        let plain = !key.mods.shift && !key.mods.cmd && !key.mods.ctrl && !key.mods.alt;
        if !plain || !matches!(key.key, Key::Tab | Key::Escape) {
            return false;
        }
        let Some(text) = self.offered_suggestion(host).map(str::to_owned) else { return false };
        if self.draft(host).is_some_and(|d| d.edit.preedit().is_some()) {
            return false;
        }
        let Host::Chat(id) = host else { return false };
        let id = id.clone();
        self.dismiss_suggestion(&id);
        if key.key == Key::Escape {
            log::info!("{LOG} dismissed");
            return true;
        }
        log::info!("{LOG} accepted");
        let draft = self.draft_mut(host);
        draft.edit = field::edit_of(&ui::composer::parse_display(&text));
        draft.from_ai.push(text);
        let end = draft.edit.text.len();
        draft.edit.set_caret(end);
        // A suggestion that starts with a `/command` opens the slash menu, as typed text would.
        self.composer_changed(host);
        tx.focus(format!("{}-field", host.key()), true);
        true
    }
}

/// Settings → Preferences' Composer group.
pub(crate) fn settings_group(s: &State, t: &'static theme::Tokens) -> El {
    let on = prompt_suggestion::enabled(&s.settings);
    let row = switch_row(
        t,
        "prompt-suggestions",
        "Show prompt suggestions",
        "Show the next prompt an agent predicts in the empty composer. Turning this off hides suggestions now. Agents stop predicting them only when newly started.",
        on,
        move |e| {
            e.on_press(move |s: &mut State| {
                log::info!("{LOG} turned {}", if on { "off" } else { "on" });
                s.session.composer.suggestions.clear();
                s.set_setting(prompt_suggestion::SETTING, serde_json::json!(!on));
            })
        },
    );
    described(t, "composer-settings", "Composer", "Help while you write to an agent.", vec![], vec![card(t, "composer-settings-card", vec![row, crate::composer_opencode::enter_steers_row(s, t)])])
}
