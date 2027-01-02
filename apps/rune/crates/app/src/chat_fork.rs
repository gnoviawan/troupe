//! "Fork chat" and "Edit from here": the host copies a Claude, Codex, OpenCode or Pi chat into a new one
//! (`fork_session`), which then opens. A fork before a message has that message in its composer.

use model::acp::fork::{ForkSupport, PI_CONFIG_ID, fork_draft};
use model::chats::Chat;
use model::log_ids::{redact_in, redact_session_id};
use model::settings::accounts::Provider;
use rune::{El, col, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::chat::fork::{EDIT_FROM_HERE, FORK_CHAT, FORK_ICON, ForkOffer};
use ui::overlay::{MenuItem, ToastKind};

use crate::composer::Host;
use crate::sync::Pending;
use crate::{Route, State};

const LOG: &str = "[chat-fork]";
const FAILED: &str = "Could not fork this chat";
const RUNNING: &str = "A fork is being made.";

/// The fork the host is making. One at a time.
pub(crate) struct Forking {
    source: String,
    /// The text for the new chat's composer.
    draft: Option<String>,
    toast: u64,
}

/// The host's words without the code in front of them.
fn reason(error: &WsError) -> String {
    match error.code.as_str() {
        "not_implemented" => return "Update Troupe on the host to fork chats.".into(),
        "forbidden" => return "This device cannot change chats on the host.".into(),
        _ => {}
    }
    let message = error.message.trim();
    match message.split_once(": ") {
        Some((code, rest)) if code.contains('_') && code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') => rest.to_owned(),
        _ => message.to_owned(),
    }
}

impl State {
    /// What forking `session` offers here.
    pub(crate) fn fork_support(&self, session: &str) -> Option<ForkSupport> {
        // A chat's own window stays on that chat.
        if !self.writes_admitted() || matches!(self.route, Route::ThreadWindow(_)) {
            return None;
        }
        // The host refuses it: a copy in a teammate's home is no teammate's chat.
        if self.crew_chat_member(session).is_some() {
            return None;
        }
        let acp = &self.session.chat.acp;
        match self.session.chats.get(session) {
            Some(chat) if chat.discovered || chat.is_crew() || !crate::rail_menus::can_rename(chat) => return None,
            Some(_) => {}
            None if self.notes_project(session).is_none() && !self.is_quick_chat(session) => return None,
            None => {}
        }
        acp.fork_support(session, self.chat_config_id(session).as_deref())
    }

    pub(crate) fn forking(&self) -> bool {
        self.session.chat.fork.is_some()
    }

    /// None when the chat offers no fork, else why it cannot be forked now.
    fn fork_offer(&self, session: &str) -> Option<Option<&'static str>> {
        self.fork_support(session)?;
        Some(if self.forking() { Some(RUNNING) } else { self.session.chat.acp.fork_blocked_reason(session) })
    }

    fn fork_draft_of(&self, session: &str, message: &str) -> Option<String> {
        if !self.fork_support(session)?.at_message {
            return None;
        }
        let message = self.session.chat.acp.fork_point(session, message)?;
        Some(fork_draft(message, &self.notes_of(session))).filter(|draft| !draft.trim().is_empty())
    }

    /// Tells the transcript of `session` which messages offer "Edit from here".
    pub(crate) fn offer_forks(&self, session: &str) {
        let chat = &self.session.chat;
        let offer = self.fork_support(session).filter(|support| support.at_message).map(|_| ForkOffer {
            points: chat.acp.fork_points(session),
            busy: self.forking(),
            start: |s: &mut State, session, message| s.fork_chat(session, Some(message)),
        });
        chat.reader.offer_fork(session, offer);
    }

    /// Asks the host for a fork of `session`, whole or up to the message `before`.
    pub(crate) fn fork_chat(&mut self, session: &str, before: Option<&str>) {
        if self.forking() {
            return log::info!("{LOG} ignored: another fork is being made");
        }
        let mut payload = json!({ "sessionId": session });
        let draft = match before {
            Some(message) => {
                let Some(draft) = self.fork_draft_of(session, message) else {
                    return log::info!("{LOG} ignored: the message offers no fork");
                };
                payload["beforeMessageId"] = json!(message);
                // The new chat opens beside this one.
                self.focus_chat_pane(session);
                Some(draft)
            }
            None => {
                match self.fork_offer(session) {
                    Some(None) => {}
                    Some(Some(why)) => {
                        self.toasts.push(self.now, ToastKind::Info, why, None);
                        return;
                    }
                    None => return log::info!("{LOG} ignored: the chat offers no fork"),
                }
                None
            }
        };
        log::info!("{LOG} forking {} {}", redact_session_id(session), if draft.is_some() { "before a message" } else { "whole" });
        let title = if draft.is_some() { "Opening a new chat from here…" } else { "Forking chat…" };
        let toast = self.toasts.push(self.now, ToastKind::Loading, title, None);
        self.toasts.stick(toast);
        self.session.chat.fork = Some(Forking { source: session.to_owned(), draft, toast });
        self.command(WsRequestType::ForkSession, payload, Pending::ForkChat);
    }

    pub(crate) fn fork_settled(&mut self, result: Result<Option<Value>, WsError>) {
        let Some(Forking { source, draft, toast }) = self.session.chat.fork.take() else { return };
        self.toasts.dismiss(toast);
        let entry = match result {
            Ok(entry) => entry.unwrap_or_default(),
            Err(error) if crate::chat::is_outcome_uncertain(&error) => {
                log::warn!("{LOG} the outcome for {} is unknown: {}", redact_session_id(&source), error.code);
                self.list_chats();
                self.toasts.push(self.now, ToastKind::Warning, "The fork may not be finished", Some("Look for the new chat in the chat list."));
                return;
            }
            Err(error) => {
                log::warn!("{LOG} forking {} failed: {}: {}", redact_session_id(&source), error.code, redact_in(&error.message, &source));
                return self.toast_error(FAILED, &reason(&error));
            }
        };
        let Ok(chat) = serde_json::from_value::<Chat>(entry.clone()) else {
            log::warn!("{LOG} the host's answer for {} names no chat", redact_session_id(&source));
            self.list_chats();
            self.toasts.push(self.now, ToastKind::Warning, "The fork may not be finished", Some("Look for the new chat in the chat list."));
            return;
        };
        let id = chat.session_id.clone();
        log::info!("{LOG} forked {} into {}", redact_session_id(&source), redact_session_id(&id));
        self.adopt_fork(&source, chat, &entry);
        if let Some(draft) = draft {
            // A saved draft: the fork's history no longer holds this message.
            self.restore_saved_text(&Host::Chat(id.clone()), &draft);
        }
        if self.overlays.is_open(crate::DRAWER) {
            self.close(crate::DRAWER);
        }
        self.open_chat(&id);
        self.request_launch_focus(&id);
    }

    /// The chat list and the index learn the fork before the next list brings it.
    fn adopt_fork(&mut self, source: &str, chat: Chat, entry: &Value) {
        let id = chat.session_id.clone();
        if let Some(namespace) = entry.get("stableAgentNamespace").and_then(Value::as_str) {
            self.session.composer.namespaces.insert(id.clone(), namespace.to_owned());
        }
        if self.session.chats.get(&id).is_none() {
            self.session.chats.list_mut().insert(0, chat);
        }
        if let Some(row) = model::acp::index_entry_from_summary(entry) {
            self.session.chat.acp.adopt_listed_index(std::slice::from_ref(&row));
            let known = |e: &serde_json::Map<String, Value>| e.get("id").and_then(Value::as_str) == Some(id.as_str());
            if !self.rail.listed.iter().any(known) {
                self.rail.listed.push(row);
            }
        }
        let config = self.chat_config_id(&id).or_else(|| self.chat_config_id(source));
        // Pi and OpenCode have no accounts in Troupe.
        if config.as_deref() == Some(PI_CONFIG_ID) || config.as_ref().is_some_and(|config| self.session.chat.acp.opencode_config(config)) {
            return;
        }
        let provider = config.as_deref().and_then(model::settings::account_chip::provider_for_config).unwrap_or(Provider::Claude);
        let group = self.account_group_mut(provider);
        if let Some(snapshot) = &group.snapshot {
            let own = snapshot.get("chatAccounts").and_then(|chats| chats.get(source)?.as_str()).map(str::to_owned);
            let kept = own.is_some();
            if kept {
                group.ack_chat(&id, own);
            }
            self.accounts_reload(provider);
            if kept && provider == Provider::Codex {
                // Known before the fork opens, so that the next list restarts nothing.
                let mut chats = self.session.chat.acp.book.own_account_chats.clone();
                chats.insert(id);
                self.acp_step(model::acp::Event::SetOwnAccountChats(chats.into_iter().collect()));
            }
        }
    }
}

/// "Fork chat" in the rail's chat menu.
pub(crate) fn menu_item(s: &State, session: &str) -> Option<MenuItem> {
    let blocked = s.fork_offer(session)?;
    let session = session.to_owned();
    let item = MenuItem::new(FORK_CHAT).icon(FORK_ICON).disabled(blocked.is_some()).on_select(move |s: &mut State| {
        s.close(crate::rail::CHAT_MENU);
        s.fork_chat(&session, None);
    });
    Some(match blocked {
        Some(why) => item.help(why),
        None => item,
    })
}

/// A sheet row that closes `sheet` and forks; a blocked one says why under its label.
fn sheet_row(t: &Tokens, key: &str, label: &str, sheet: &'static str, blocked: Option<&str>, session: &str, before: Option<&str>) -> El {
    let row = ui::mobile::sheet_row(t, FORK_ICON, label, false).key(key.to_owned());
    if let Some(why) = blocked {
        return col()
            .key(format!("{key}-row"))
            .w_full()
            .opacity(0.7)
            .child(row.disabled(true))
            .child(text(why.to_owned()).font(ui::type_::TEXT_TOUCH).color(t.colors.muted_foreground).wrap().px(36.0).pb(8.0));
    }
    let (session, before) = (session.to_owned(), before.map(str::to_owned));
    row.on_press(move |s: &mut State| {
        s.close(sheet);
        s.fork_chat(&session, before.as_deref());
    })
}

/// "Fork chat" in a phone sheet.
pub(crate) fn chat_row(s: &State, t: &Tokens, key: &str, sheet: &'static str, session: &str) -> Option<El> {
    Some(sheet_row(t, key, FORK_CHAT, sheet, s.fork_offer(session)?, session, None))
}

/// "Edit from here" in a message's phone sheet.
pub(crate) fn message_row(s: &State, t: &Tokens, session: &str, message: &str) -> Option<El> {
    s.fork_draft_of(session, message)?;
    let blocked = s.forking().then_some(RUNNING);
    Some(sheet_row(t, "message-sheet-fork", EDIT_FROM_HERE, crate::chat_select::MESSAGE_SHEET, blocked, session, Some(message)))
}

#[cfg(test)]
#[path = "chat_fork_tests.rs"]
mod tests;
