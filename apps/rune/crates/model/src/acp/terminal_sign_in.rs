//! "Sign in" on the error of a turn that failed for want of a login, for an agent that signs
//! in through a terminal. Neither the reply to a prompt nor `prompt_complete` leaves its code
//! on the session, so the failure is kept here until the chat moves on.

use std::collections::BTreeMap;

use serde_json::Value;

use super::super::host_error::{self, HostError};
use super::super::setup_error::{joined, whole_number};
use super::super::turn::{PromptCompleteEvent, note_for_stop_reason};
use super::super::types::{ChatMessage, SessionStatus};
use super::super::{Effect, State, js};
use super::{AuthRetry, PICKER_UNAVAILABLE, SIGNED_IN_AGAIN, is_auth_retriable};
use crate::selector::{canonical_agent_id, registry_config_id};
use crate::settings::account_chip::provider_for_config;

/// ACP `authRequired`.
const AUTH_REQUIRED: f64 = -32000.0;
const SOURCE: &str = "acp.terminalSignIn";
const GENERIC: &str = "error";

/// What says a login is missing when no code does. Narrower than the setup classifier: a
/// turn's error may speak of an author or a forbidden path.
const WORDS: [&str; 16] = [
    "authenticat",
    "auth required",
    "auth_required",
    "auth failed",
    "unauthoriz",
    "unauthoris",
    "not logged in",
    "logged out",
    "login required",
    "requires sign-in",
    "not signed in",
    "credential",
    "token expired",
    "token_expired",
    "please log in",
    "please login",
];

/// A turn that failed for want of a login.
#[derive(Clone, Debug, PartialEq)]
struct Failure {
    agent_id: String,
    turn_id: Option<String>,
    message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Book {
    failures: BTreeMap<String, Failure>,
    /// Chats that reload after a sign-in, with the transcript they showed.
    reloads: BTreeMap<String, Vec<ChatMessage>>,
}

fn bare(error: &str) -> &str {
    error.strip_prefix("Error: ").unwrap_or(error)
}

/// Whether a turn's failure asks for a sign-in.
fn wants_sign_in(message: &str, code: Option<f64>, host_code: Option<&str>) -> bool {
    if host_code.is_some_and(|code| host_error::PROVIDER.contains(&code)) {
        return false;
    }
    if code == Some(AUTH_REQUIRED) || host_code == Some(host_error::AUTH_REQUIRED) || message.starts_with("ACP_AUTH_REQUIRED") {
        return true;
    }
    let text = message.to_ascii_lowercase();
    let worded = WORDS.iter().any(|word| text.contains(word))
        || joined(&text, "api", "key")
        || joined(&text, "sign", "in")
        || whole_number(&text, "401");
    worded && is_auth_retriable(&HostError::new(message.to_owned(), host_code.map(str::to_owned)))
}

/// Claude, Codex and Antigravity sign in through their accounts.
fn own_flow(config_id: &str) -> bool {
    provider_for_config(&registry_config_id(canonical_agent_id(config_id))).is_some()
}

impl State {
    /// The first terminal sign-in method `agent_id` advertises.
    fn terminal_method(&self, agent_id: &str) -> Option<&Value> {
        let agent = self.agents.get(agent_id)?;
        // OpenCode has a sign-in flow of its own.
        if self.opencode_agent(agent_id).is_some() {
            return None;
        }
        if agent.get("hostAuthReady") == Some(&Value::Bool(true)) {
            return None;
        }
        agent.get("authMethods")?.as_array()?.iter().find(|method| {
            method.get("type").and_then(Value::as_str) == Some("terminal")
                && method.get("id").and_then(Value::as_str).is_some_and(|id| !crate::js_trim(id).is_empty() && id != "gateway")
        })
    }

    fn signs_in_by_terminal(&self, session_id: &str, agent_id: &str) -> bool {
        if self.terminal_method(agent_id).is_none() {
            return false;
        }
        let indexed = || {
            let row = self.session_index.iter().find(|row| row.get("id").and_then(Value::as_str) == Some(session_id))?;
            row.get("agentConfigId").and_then(Value::as_str).map(str::to_owned)
        };
        !self.config_id_for_agent(agent_id).or_else(indexed).is_some_and(|config| own_flow(&config))
    }

    /// The reply to a prompt was a refusal.
    pub(crate) fn note_refused_prompt(&mut self, agent_id: &str, session_id: &str, turn_id: &str, message: &str, code: Option<&str>) {
        let known = self.book.auth_retry.terminal.failures.get(session_id).is_some_and(|f| f.turn_id.as_deref() == Some(turn_id));
        if known || !wants_sign_in(message, None, code) || !self.signs_in_by_terminal(session_id, agent_id) {
            return;
        }
        let failure = Failure { agent_id: agent_id.to_owned(), turn_id: Some(turn_id.to_owned()), message: message.to_owned() };
        self.book.auth_retry.terminal.failures.insert(session_id.to_owned(), failure);
    }

    /// A turn ended. One that failed for want of a login shows why, as its code is nowhere else.
    pub(crate) fn note_ended_turn(&mut self, event: &PromptCompleteEvent, fx: &mut Vec<Effect>) {
        let session_id = event.session_id.as_str();
        let error = event.error.as_ref().filter(|_| event.stop_reason == GENERIC);
        let message = error.and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or_default();
        let code = js::finite(error.and_then(|e| e.get("code")));
        let provider = error.and_then(|e| e.get("providerCode")).and_then(Value::as_str);
        let turn_id = event.turn_id.as_deref().filter(|id| !id.is_empty());
        let known = self.book.auth_retry.terminal.failures.get(session_id).is_some_and(|f| turn_id.is_some() && f.turn_id.as_deref() == turn_id);
        let wanted = error.is_some() && (known || wants_sign_in(message, code, provider)) && self.signs_in_by_terminal(session_id, &event.agent_id);
        if !wanted {
            if !known {
                self.book.auth_retry.terminal.failures.remove(session_id);
            }
            return;
        }
        let Some(session) = self.sessions.get_mut(session_id) else { return };
        if session.agent_id != event.agent_id || session.status != SessionStatus::Active {
            return;
        }
        let shown = session.last_error.as_ref().and_then(Option::as_deref);
        let message = if message.is_empty() { "Authentication required" } else { message };
        if shown.is_none() || shown.map(str::to_owned) == note_for_stop_reason(GENERIC) {
            session.last_error = Some(Some(message.to_owned()));
        }
        if code.is_some() {
            session.last_error_code = Some(code);
        }
        let failure = Failure { agent_id: event.agent_id.clone(), turn_id: turn_id.map(str::to_owned), message: message.to_owned() };
        self.book.auth_retry.terminal.failures.insert(session_id.to_owned(), failure);
        fx.push(Effect::info(SOURCE, "A turn failed for want of a sign-in; the chat offers its terminal sign-in".into()));
    }

    /// The agent's own sign-in failed, and the chat now shows `message`.
    pub(super) fn reword_sign_in_failure(&mut self, session_id: &str, turn_id: &str, message: &str) {
        if let Some(failure) = self.book.auth_retry.terminal.failures.get_mut(session_id).filter(|f| f.turn_id.as_deref() == Some(turn_id)) {
            message.clone_into(&mut failure.message);
        }
    }

    /// The terminal method that mends the error `session_id` shows, when its config is
    /// `config_id`. None while the agent still signs in by itself.
    #[must_use]
    pub fn terminal_sign_in(&self, session_id: &str, config_id: &str) -> Option<&Value> {
        if own_flow(config_id) {
            return None;
        }
        let session = self.sessions.get(session_id)?;
        if session.status != SessionStatus::Active || session.turn_busy() || self.is_reloading(session_id) || self.is_retrying_crashed(session_id) {
            return None;
        }
        let shown = bare(session.last_error.as_ref()?.as_deref()?);
        let book = &self.book.auth_retry;
        if book.retries.values().any(|r| matches!(r, AuthRetry::Prompt { session_id: id, .. } if id == session_id)) {
            return None;
        }
        let noted = book.terminal.failures.get(session_id).is_some_and(|f| {
            f.agent_id == session.agent_id && (shown == f.message || shown == PICKER_UNAVAILABLE || Some(shown) == note_for_stop_reason(GENERIC).as_deref())
        });
        // A chat read back from its history keeps the code of its last turn.
        let restored = shown != SIGNED_IN_AGAIN && session.last_error_code.flatten() == Some(AUTH_REQUIRED) && !shown.starts_with("The provider");
        if noted || restored { self.terminal_method(&session.agent_id) } else { None }
    }

    /// The chat's agent signed in through its terminal, and the chat reloads next: once it is
    /// back on a new process, it offers Retry.
    pub fn expect_signed_in_reload(&mut self, session_id: &str) {
        let shown = self.messages.get(session_id).cloned().unwrap_or_default();
        self.book.auth_retry.terminal.reloads.insert(session_id.to_owned(), shown);
    }

    /// The reload that was to follow a sign-in does not run.
    pub fn drop_signed_in_reload(&mut self, session_id: &str) {
        self.book.auth_retry.terminal.reloads.remove(session_id);
    }

    pub(crate) fn move_signed_in_reload(&mut self, from: &str, to: &str) {
        let reloads = &mut self.book.auth_retry.terminal.reloads;
        if let Some(shown) = reloads.remove(from) {
            reloads.insert(to.to_owned(), shown);
        }
    }

    /// A reload of `session_id` ended.
    pub(crate) fn signed_in_reload_ended(&mut self, session_id: &str, reopened: bool, superseded: bool, fx: &mut Vec<Effect>) {
        let Some(shown) = self.book.auth_retry.terminal.reloads.remove(session_id) else { return };
        if !reopened {
            // The history read for the reload may lack the prompt, which must stay on screen.
            if !superseded && self.sessions.get(session_id).is_some_and(|s| !s.turn_busy()) {
                self.restore_failed_prompt(session_id, &shown);
            }
            return fx.push(Effect::warn(SOURCE, "The chat did not come back after its sign-in".into()));
        }
        self.book.auth_retry.terminal.failures.remove(session_id);
        if self.sessions.get(session_id).is_none_or(|s| s.turn_busy()) || !self.restore_failed_prompt(session_id, &shown) {
            return fx.push(Effect::info(SOURCE, "The chat went on elsewhere during its sign-in".into()));
        }
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.last_error = Some(Some(SIGNED_IN_AGAIN.to_owned()));
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
        fx.push(Effect::info(SOURCE, "The chat is on a new agent process after its sign-in".into()));
    }
}

#[cfg(test)]
#[path = "terminal_sign_in_tests.rs"]
mod tests;
