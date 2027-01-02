//! The dock of a Codex chat made on another model provider, and the marks a create or a reopen
//! carries for a Codex agent.

use model::acp::{Effect, Event};
use model::log_ids::redact_session_id;
use model::settings::accounts::Provider;
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsError;
use ui::chat::codex_reopen::{Mismatch, mismatch_notice};

use crate::State;

impl State {
    /// Marks a `create_session` of a one-shot run and a reopen that may continue elsewhere.
    pub(crate) fn mark_session_call(&self, effect: &Effect, payload: &mut Value) {
        let acp = &self.session.chat.acp;
        match effect {
            Effect::NewSession { agent_id, .. } if acp.creates_one_shot(effect) && acp.keeps_one_shots_out(agent_id) => {
                payload["oneShot"] = json!(true);
            }
            // A chat's own window stays on the session it was opened for.
            Effect::LoadSession { agent_id, .. } | Effect::ResumeSession { agent_id, .. }
                if acp.may_continue_fresh(agent_id) && !matches!(self.route, crate::Route::ThreadWindow(_)) =>
            {
                payload["continueIfMissing"] = json!(true);
            }
            _ => {}
        }
    }

    /// A reopen's answer that continues the chat in another session.
    pub(crate) fn codex_reopen_settled(&mut self, effect: &Effect, result: &Result<Option<Value>, WsError>) {
        match effect {
            Effect::LoadSession { session_id, .. } | Effect::ResumeSession { session_id, .. } => {
                let next = result.as_ref().ok().and_then(Option::as_ref).and_then(|r| r.pointer("/continuedIn/newSessionId")).and_then(Value::as_str);
                if let Some(next) = next {
                    self.list_continuation(session_id, next);
                }
            }
            _ => {}
        }
    }

    fn list_continuation(&mut self, from: &str, to: &str) {
        log::info!("[chat] {} goes on in a fresh session", redact_session_id(from));
        if let Some(namespace) = self.session.composer.namespaces.get(from).cloned() {
            self.session.composer.namespaces.insert(to.to_owned(), namespace);
        }
        if self.session.chats.get(to).is_none()
            && let Some(mut chat) = self.session.chats.get(from).cloned()
        {
            chat.session_id = to.to_owned();
            chat.continued_from = Some(from.to_owned());
            chat.absorbed.clear();
            self.session.chats.list_mut().insert(0, chat);
        }
        if self.session.chat.acp.book.own_account_chats.contains(from) {
            // Known before the list is read again, so that read restarts nothing.
            let mut chats = self.session.chat.acp.book.own_account_chats.clone();
            chats.insert(to.to_owned());
            self.acp_step(Event::SetOwnAccountChats(chats.into_iter().collect()));
            self.accounts_reload(Provider::Codex);
        }
        self.list_chats();
    }
}

/// The dock of a stopped chat that was made on another model provider.
pub(crate) fn mismatch_dock(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let reason = s.session.chat.acp.provider_mismatch(session_id)?;
    s.fork_support(session_id)?;
    let spec = Mismatch { key: format!("chat-mismatch-{session_id}"), reason, busy: s.forking(), phone };
    let (fork, retry, new) = (session_id.to_owned(), session_id.to_owned(), session_id.to_owned());
    Some(mismatch_notice(
        t,
        spec,
        move |s: &mut State| s.fork_chat(&fork, None),
        move |s: &mut State| s.resume_stopped_chat(&retry),
        move |s: &mut State| s.stopped_new_chat(&new),
    ))
}
