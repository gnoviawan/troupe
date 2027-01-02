//! "Also delete in OpenCode" in the confirm that deletes a stopped OpenCode chat. Without
//! that choice OpenCode keeps its copy of the chat.

use model::chats::Chat;
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::ConfirmDialog;
use ui::type_::{TEXT_TOUCH, TEXT_XS};

use crate::State;
use crate::rail_delete::DeleteScope;

pub(crate) const KEY: &str = "delete-chat-opencode";
pub(crate) const LABEL: &str = "Also delete in OpenCode";

/// The choice in the open confirm.
#[derive(Default)]
pub struct Choice {
    /// The chat whose box is ticked.
    ticked: Option<String>,
    /// The chat whose confirm was accepted with the box ticked.
    confirmed: Option<String>,
}

impl Choice {
    /// The confirm closed or opens anew.
    pub(crate) fn reset(&mut self) {
        self.ticked = None;
    }
}

fn checkbox(t: &Tokens, chat: &str, checked: bool, phone: bool) -> El {
    let (min_h, font) = if phone { (44.0, TEXT_TOUCH) } else { (24.0, TEXT_XS) };
    let chat = chat.to_owned();
    row()
        .key(KEY)
        .role("checkbox")
        .label(LABEL)
        .checked(checked)
        .focusable(true)
        .gap(8.0)
        .min_h(min_h)
        .items_center()
        .child(ui::git::checkbox(t, checked, false))
        .child(text(LABEL).font(font).color(t.colors.muted_foreground))
        .on_press(move |s: &mut State| {
            let choice = &mut s.rail.opencode_delete;
            choice.ticked = if choice.ticked.as_deref() == Some(chat.as_str()) { None } else { Some(chat.clone()) };
        })
}

/// `dialog` with the choice, when deleting `chat` removes a stopped OpenCode chat.
pub(crate) fn offer(s: &State, t: &Tokens, dialog: ConfirmDialog, chat: &Chat, scope: DeleteScope) -> ConfirmDialog {
    if !s.deleted_with(chat, scope).iter().any(|id| s.stopped_opencode(id)) {
        return dialog;
    }
    let checked = s.rail.opencode_delete.ticked.as_deref() == Some(chat.session_id.as_str());
    dialog.extra(checkbox(t, &chat.session_id, checked, s.session.terms.phone.get()))
}

impl State {
    /// The sessions a delete of `chat` removes, as the chat list knows them.
    fn deleted_with(&self, chat: &Chat, scope: DeleteScope) -> Vec<String> {
        let mut ids = vec![chat.session_id.clone()];
        if scope == DeleteScope::Conversation {
            ids.extend(chat.absorbed.iter().cloned());
            let mut at = chat.continued_from.clone().or_else(|| self.session.chats.get(&chat.session_id)?.continued_from.clone());
            while let Some(id) = at.filter(|id| !ids.contains(id)) {
                at = self.session.chats.get(&id).and_then(|c| c.continued_from.clone());
                ids.push(id);
            }
        }
        ids
    }

    fn stopped_opencode(&self, session: &str) -> bool {
        if self.session.chats.get(session).is_some_and(|chat| chat.discovered) {
            return false;
        }
        self.session.chat.acp.stopped_opencode_chat(session, self.chat_config_id(session).as_deref())
    }

    /// Runs `delete`, which closes the confirm of `chat` and deletes it, with its choice.
    pub(crate) fn confirm_opencode_choice(&mut self, chat: &str, delete: impl FnOnce(&mut Self)) {
        let choice = &mut self.rail.opencode_delete;
        choice.confirmed = choice.ticked.take().filter(|ticked| ticked == chat);
        delete(self);
        self.rail.opencode_delete.confirmed = None;
    }

    /// Tells the model what the delete of `ids`, the sessions of `chat`, does in OpenCode.
    pub(crate) fn choose_opencode_delete(&mut self, chat: &str, ids: &[String]) {
        let delete = self.rail.opencode_delete.confirmed.take().as_deref() == Some(chat);
        for id in ids {
            if self.stopped_opencode(id) {
                log::info!("[acp-opencode] deleting a stopped chat (in OpenCode too: {delete})");
                self.session.chat.acp.choose_opencode_delete(id, delete);
            }
        }
    }

    /// Marks the request that deletes a stopped chat's session in OpenCode.
    pub(crate) fn mark_opencode_delete(&self, session: &str, payload: &mut Value) {
        if self.session.chat.acp.deletes_stored_opencode(session) {
            payload["stored"] = json!(true);
        }
    }

    /// The host could not delete the session in OpenCode. The chat still goes from Troupe.
    pub(crate) fn opencode_delete_failed(&mut self, session: &str, why: &str) {
        if self.session.chat.acp.deletes_stored_opencode(session) {
            log::warn!("[acp-opencode] the session of a stopped chat stays in OpenCode");
            self.toast_error("Could not delete this chat in OpenCode", why);
        }
    }
}

#[cfg(test)]
#[path = "opencode_delete_tests.rs"]
mod tests;
