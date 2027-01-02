//! Forking a chat from its menus and from the dock of a chat made on another model provider,
//! and the marks a create or a reopen carries for a Codex agent.

use model::acp::fork::Listed;
use model::acp::{Effect, Event};
use model::chats::Chat;
use model::log_ids::redact_session_id;
use model::settings::accounts::Provider;
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons::GIT_BRANCH;
use troupe_protocol::ws::{ForkSessionPayload, WsError, WsRequestType};
use ui::chat::fork::{FORK_CHAT, FORK_HERE, FORKING, Mismatch, mismatch_notice};
use ui::overlay::{MenuItem, ToastKind};

use crate::State;
use crate::sync::Pending;

fn fork_label(s: &State, session_id: &str) -> &'static str {
    if s.session.chat.acp.is_forking(session_id) { FORKING } else { FORK_CHAT }
}

impl State {
    /// Whether the chat's menus offer to fork the whole chat.
    pub(crate) fn can_fork_chat(&self, session_id: &str) -> bool {
        self.writes_admitted()
            && self.session.chat.acp.fork_support_listed(session_id, || self.chat_config_id(session_id)).whole
            && !self.session.chats.get(session_id).is_some_and(|c| c.is_crew() || c.discovered)
    }

    /// Fork the chat, up to the turn of `message_id` or whole.
    pub(crate) fn fork_chat(&mut self, session_id: &str, message_id: Option<String>) {
        let row = self.session.chats.get(session_id);
        let listed = Listed {
            config_id: self.chat_config_id(session_id),
            cwd: row.and_then(|c| c.cwd.clone()).filter(|cwd| !cwd.is_empty()),
            project_id: row.and_then(|c| c.project_id.clone()).filter(|p| !p.is_empty()),
        };
        self.acp_step(Event::ForkChat(session_id.to_owned(), message_id, Some(listed)));
    }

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

    /// Runs a fork effect; any other effect comes back.
    pub(crate) fn run_fork_effect(&mut self, effect: Effect) -> Option<Effect> {
        match &effect {
            Effect::ForkSession { agent_id, session_id, after_turn, .. } => {
                log::info!("[chat] fork {}", redact_session_id(session_id));
                let payload = ForkSessionPayload { agent_id: agent_id.clone(), session_id: session_id.clone(), after_turn: after_turn.clone() };
                let toast = self.toasts.push(self.now, ToastKind::Loading, "Forking chat…", None);
                self.toasts.stick(toast);
                self.session.chat.lifecycle.fork_toasts.insert(session_id.clone(), toast);
                self.command(WsRequestType::ForkSession, json!(payload), Pending::Agent(Box::new(effect)));
            }
            Effect::ChatForked { session_id, session, own_account, .. } => {
                self.list_fork(session_id, session);
                if *own_account {
                    self.accounts_reload(Provider::Codex);
                }
                self.list_chats();
                if matches!(self.route, crate::Route::ThreadWindow(_)) {
                    self.pop_out_chat(session_id);
                } else {
                    self.open_chat(session_id);
                }
            }
            _ => return Some(effect),
        }
        None
    }

    /// The new chat is in the list before the host's next list lands.
    fn list_fork(&mut self, session_id: &str, session: &Value) {
        if let Some(namespace) = session.get("stableAgentNamespace").and_then(Value::as_str).filter(|ns| !ns.is_empty()) {
            self.session.composer.namespaces.insert(session_id.to_owned(), namespace.to_owned());
        }
        if self.session.chats.get(session_id).is_some() {
            return;
        }
        match serde_json::from_value::<Chat>(session.clone()) {
            Ok(chat) => {
                self.session.chats.list_mut().insert(0, chat);
                self.rail.listed.extend(model::acp::index_entry_from_summary(session));
            }
            Err(e) => log::warn!("[chat] unreadable list entry of a fork: {e}"),
        }
    }

    /// A fork's answer, or a reopen's that continues the chat in another session.
    pub(crate) fn fork_command_settled(&mut self, effect: &Effect, result: &Result<Option<Value>, WsError>) {
        match effect {
            Effect::ForkSession { session_id, .. } => {
                if let Some(toast) = self.session.chat.lifecycle.fork_toasts.remove(session_id) {
                    self.toasts.dismiss(toast);
                }
            }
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

/// "Fork this chat" in a chat's menu.
pub(crate) fn menu_item(s: &State, session_id: &str, menu: &'static str) -> Option<MenuItem> {
    if !s.can_fork_chat(session_id) {
        return None;
    }
    let id = session_id.to_owned();
    let busy = s.session.chat.acp.is_forking(session_id);
    Some(MenuItem::new(fork_label(s, session_id)).icon(&GIT_BRANCH).disabled(busy).on_select(move |s: &mut State| {
        s.close(menu);
        s.fork_chat(&id, None);
    }))
}

/// "Fork this chat" in the phone's More sheet, or "Fork from here" in a message's.
pub(crate) fn sheet_row(s: &State, t: &Tokens, session_id: &str, message_id: Option<&str>, sheet: &'static str) -> Option<El> {
    let acp = &s.session.chat.acp;
    let (offered, label, key) = match message_id {
        Some(message) => (s.writes_admitted() && acp.offers_fork_at(session_id, message), FORK_HERE, "message-sheet-fork"),
        None => (s.can_fork_chat(session_id), FORK_CHAT, "more-fork-chat"),
    };
    if !offered {
        return None;
    }
    if acp.is_forking(session_id) {
        return Some(ui::mobile::sheet_row(t, &GIT_BRANCH, FORKING, false).key(key).disabled(true).opacity(0.7));
    }
    let (id, message) = (session_id.to_owned(), message_id.map(str::to_owned));
    Some(ui::mobile::sheet_row(t, &GIT_BRANCH, label, false).key(key).on_press(move |s: &mut State| {
        s.close(sheet);
        s.fork_chat(&id, message.clone());
    }))
}

/// The dock of a stopped chat that was made on another model provider.
pub(crate) fn mismatch_dock(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let acp = &s.session.chat.acp;
    let reason = acp.provider_mismatch(session_id)?;
    let spec = Mismatch { key: format!("chat-mismatch-{session_id}"), reason, busy: acp.is_forking(session_id), phone };
    let (fork, retry, new) = (session_id.to_owned(), session_id.to_owned(), session_id.to_owned());
    Some(mismatch_notice(
        t,
        spec,
        move |s: &mut State| s.fork_chat(&fork, None),
        move |s: &mut State| s.resume_stopped_chat(&retry),
        move |s: &mut State| s.stopped_new_chat(&new),
    ))
}
