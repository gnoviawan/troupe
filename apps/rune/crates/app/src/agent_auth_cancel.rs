//! Cancelling a Codex sign-in that waits: the picker's Cancel, the sign-in prompts' Cancel
//! sign-in, and the Cancel of the Accounts dialogs. The host sends `$/cancel_request` for the
//! pending `authenticate`, also when the agent is stopped. A sign-in the user cancelled ends without an error.

use std::collections::BTreeSet;

use model::acp::{Effect, Event};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::settings_accounts::AccountsCall;
use crate::sync::Pending;

pub(crate) const BROWSER: &str = "chat-gpt";
pub(crate) const DEVICE_CODE: &str = "chat-gpt-device-code";
/// The host's code for an `authenticate_agent` that `cancel_agent_auth` ended.
const CANCELLED: &str = "AUTHENTICATE_CANCELLED";

#[derive(Default)]
pub struct CancelUi {
    /// Agents whose sign-in the user cancelled and whose `authenticate` has not answered.
    cancelled: BTreeSet<String>,
}

/// What a reply of the Codex sign-in flows is for.
#[derive(Clone, Debug, PartialEq)]
pub enum CodexCall {
    /// `cancel_agent_auth` for an agent, and whether it was sent a second time.
    Cancel(String, bool),
    /// The temporary agent of a Sign out.
    SignOutStart,
    /// The account list a Sign in from a chat or the picker waited for.
    Listed,
}

impl CodexCall {
    pub(crate) fn pending(self) -> Pending {
        Pending::Accounts(AccountsCall::Codex(self))
    }
}

/// The other ChatGPT method, for when the agent does not offer `method`.
pub(crate) fn fallback_method<'a>(method: &'a str, advertised: &[&str]) -> &'a str {
    let other = match method {
        BROWSER => DEVICE_CODE,
        DEVICE_CODE => BROWSER,
        _ => return method,
    };
    if !advertised.contains(&method) && advertised.contains(&other) {
        log::info!("[agent-auth] {method} is not offered; using {other}");
        other
    } else {
        method
    }
}

/// Away from the host's machine the browser's localhost callback needs a paste-back, so the
/// device code goes before the browser method.
pub(crate) fn device_code_first<T>(methods: &mut [T], id: impl Fn(&T) -> &str, local: bool) {
    if local {
        return;
    }
    let at = |want: &str| methods.iter().position(|m| id(m) == want);
    if let (Some(browser), Some(code)) = (at(BROWSER), at(DEVICE_CODE))
        && browser < code
    {
        methods[browser..=code].rotate_right(1);
    }
}

impl State {
    pub(crate) fn codex_call_answered(&mut self, call: CodexCall, result: Result<Option<Value>, WsError>) {
        match call {
            CodexCall::Cancel(agent_id, again) => self.agent_auth_cancel_answered(agent_id, again, result),
            CodexCall::SignOutStart => self.codex_sign_out_started(result),
            CodexCall::Listed => self.recovery_listed(result),
        }
    }

    pub(crate) fn is_codex_config(&self, config_id: &str) -> bool {
        match self.session.composer.agents.iter().find(|a| a.id == config_id) {
            Some(agent) => model::acp::codex_auth::is_codex_config(&agent.raw) || agent.raw["command"].as_str().is_some_and(|c| c.contains("codex-acp")),
            None => model::acp::codex_auth::is_codex_config(&json!({ "id": config_id })),
        }
    }

    /// Whether this client waits for an `authenticate` of `agent_id`.
    fn authenticating(&self, agent_id: &str) -> bool {
        self.session.sync.pending.values().any(|p| matches!(p, Pending::Agent(e) if matches!(&**e, Effect::Authenticate { agent_id: a, .. } if a == agent_id)))
    }

    /// Whether the sign-in prompt of `agent_id` belongs to a Codex sign-in that can be cancelled.
    pub(crate) fn agent_auth_cancellable(&self, agent_id: &str) -> bool {
        if let Some(codex) = self.accounts_sign_in_is_codex(agent_id) {
            return codex;
        }
        let config = match self.session.composer.selector.signing_in.get(agent_id) {
            Some(sign) => Some(sign.config_id.as_str()),
            None => self
                .session
                .chat
                .acp
                .config_to_live_agent
                .iter()
                .find(|(_, live)| live.as_str() == Some(agent_id))
                .and_then(|(key, _)| key.split('\0').next()),
        };
        config.is_some_and(|config| self.is_codex_config(config)) && self.authenticating(agent_id)
    }

    /// A sign-in prompt was dismissed. True when that cancelled the sign-in behind it.
    pub(crate) fn agent_auth_cancel_prompt(&mut self, agent_id: &str) -> bool {
        if !self.agent_auth_cancellable(agent_id) {
            return false;
        }
        if self.accounts_sign_in_is_codex(agent_id).is_some() {
            self.accounts_cancel_agent_sign();
        } else {
            self.agent_auth_cancel(agent_id);
        }
        true
    }

    /// The picker's Cancel.
    pub(crate) fn selector_cancel_sign_in(&mut self, host: &Host, config_id: &str) {
        let cwd = self.selector_ctx(host).cwd;
        let project = self.project_of(host);
        if let Some(agent_id) = self.session.chat.acp.live_agent_for(config_id, &cwd, project.as_deref()) {
            self.agent_auth_cancel(&agent_id);
        }
    }

    pub(crate) fn selector_sign_in_cancellable(&self, agent_id: &str, config_id: &str) -> bool {
        self.session.composer.selector.signing_in.contains_key(agent_id) && self.is_codex_config(config_id)
    }

    /// Hide the prompt and ask the host to stop the `authenticate`. Its answer settles the
    /// sign-in, so a new one cannot join the cancelled one.
    pub(crate) fn agent_auth_cancel(&mut self, agent_id: &str) {
        if !self.agent_auth.cancel.cancelled.insert(agent_id.to_owned()) {
            return;
        }
        log::info!("[agent-auth] cancelling a sign-in");
        self.acp_step(Event::ClearPendingSignIn(agent_id.to_owned()));
        self.send_auth_cancel(agent_id.to_owned(), false);
    }

    /// The agent of a cancelled sign-in is being stopped; the host ends its `authenticate`.
    pub(crate) fn agent_auth_abandon(&mut self, agent_id: &str) {
        if self.authenticating(agent_id) {
            self.agent_auth.cancel.cancelled.insert(agent_id.to_owned());
        }
        self.acp_step(Event::ClearPendingSignIn(agent_id.to_owned()));
    }

    fn send_auth_cancel(&mut self, agent_id: String, again: bool) {
        self.call(WsRequestType::CancelAgentAuth, json!({ "agentId": agent_id }), CodexCall::Cancel(agent_id, again).pending());
    }

    fn agent_auth_cancel_answered(&mut self, agent_id: String, again: bool, result: Result<Option<Value>, WsError>) {
        match result {
            // The cancel does not queue behind the `authenticate`, so it can arrive first.
            Ok(reply) if !again && reply.as_ref().and_then(|r| r["cancelled"].as_bool()) == Some(false) => {
                if self.agent_auth.cancel.cancelled.contains(&agent_id) && self.authenticating(&agent_id) {
                    self.send_auth_cancel(agent_id, true);
                }
            }
            Ok(_) => {}
            Err(e) => {
                log::warn!("[agent-auth] cancelling a sign-in failed: {}", e.code);
                if self.agent_auth.cancel.cancelled.remove(&agent_id) {
                    let name = self.agent_auth_name(&agent_id);
                    self.toasts.push(self.now, ui::overlay::ToastKind::Error, format!("Could not cancel the {name} sign-in."), None);
                }
            }
        }
    }

    /// An `authenticate` ended. True when the user cancelled it, here or on another device.
    pub(crate) fn agent_auth_was_cancelled(&mut self, agent_id: &str, result: &Result<Option<Value>, WsError>) -> bool {
        let here = self.agent_auth.cancel.cancelled.remove(agent_id);
        let cancelled = result.as_ref().is_err_and(|e| here || e.code == CANCELLED);
        if cancelled {
            log::info!("[agent-auth] a cancelled sign-in ended");
            self.session.composer.selector.signing_in.remove(agent_id);
            if self.session.chat.acp.pending_sign_in.contains_key(agent_id) {
                self.acp_step(Event::ClearPendingSignIn(agent_id.to_owned()));
            }
            self.accounts_agent_sign_cancelled(agent_id);
        }
        cancelled
    }
}

#[cfg(test)]
#[path = "agent_auth_cancel_tests.rs"]
pub(crate) mod tests;
