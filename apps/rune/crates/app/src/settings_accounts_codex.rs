//! What only a Codex account's sign-in does: Cancel while it waits, the method order and
//! fallback, "Sign in again" and "Sign out".
//!
//! Codex answers a sign-in at once while its login works, so "Sign in again" signs out on the
//! temporary agent first. The user confirms that, and the sign-out waits until a method is
//! picked and its agent runs.

use model::acp::Event;
use model::settings::account_chip::find_account;
use model::settings::accounts::{Provider, Readiness};
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::{ConfirmDialog, ConfirmVariant, Menu, MenuItem, ToastKind};

use crate::State;
use crate::agent_auth::cancel::{CodexCall, device_code_first, fallback_method};
use crate::agent_auth::recovery::Recovery;
use crate::settings_accounts::{AgentSignIn, Target, sign_in_methods};

const NO_LOGOUT: &str = "This Codex agent does not support sign out.";

#[derive(Default)]
pub struct CodexAccountsUi {
    confirm: Option<Confirm>,
    /// The account whose next sign-in signs out first.
    replace: Option<Target>,
    /// The temporary agent that signs out before its `authenticate`.
    replacing: Option<String>,
    /// Agents stopped while they signed out: the sign-out may still have happened.
    abandoned: Vec<String>,
    pub(crate) recovery: Option<Recovery>,
}

struct Confirm {
    target: Target,
    /// Sign in again afterwards.
    again: bool,
    busy: bool,
    /// The temporary agent of a Sign out.
    agent: Option<String>,
}

/// The methods the pick shows, in order.
pub(crate) fn ordered_methods(s: &State, p: Provider) -> Vec<(&'static str, &'static str)> {
    let mut methods = sign_in_methods(p).to_vec();
    device_code_first(&mut methods, |m| m.0, s.host_is_local());
    methods
}

/// The method to run on the agent that started.
pub(crate) fn offered_method(p: Provider, method: &str, advertised: &[&str]) -> String {
    if p == Provider::Codex { fallback_method(method, advertised).to_owned() } else { method.to_owned() }
}

/// Whether Cancel stops a running sign-in.
pub(crate) fn cancellable(sign: &AgentSignIn) -> bool {
    sign.target.provider == Provider::Codex
}

fn can_log_out(s: &State, agent_id: &str) -> bool {
    s.session.chat.acp.agents.get(agent_id).and_then(|a| a.pointer("/capabilities/auth/logout")).is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
}

impl State {
    /// Whether the Accounts sign-in on `agent_id` is a Codex one; `None` when it is not theirs.
    pub(crate) fn accounts_sign_in_is_codex(&self, agent_id: &str) -> Option<bool> {
        self.active_agent_sign().filter(|sign| sign.agent_id.as_deref() == Some(agent_id)).map(|sign| cancellable(&sign))
    }

    /// Cancel of a running Codex sign-in: stop its agent and go back to the method pick. An
    /// agent still starting is stopped when it arrives. False when there is none to cancel.
    pub(crate) fn accounts_cancel_agent_sign(&mut self) -> bool {
        let Some(sign) = self.active_agent_sign().filter(|sign| sign.running() && cancellable(sign)) else { return false };
        log::info!("[settings.Accounts] codex sign-in cancelled");
        if let Some(agent_id) = &sign.agent_id {
            self.agent_auth_abandon(agent_id);
            let codex = &mut self.accounts_ui.codex;
            codex.abandoned.extend(codex.replacing.take());
            self.kill_sign_in_agent(agent_id);
        }
        self.write_agent_sign(AgentSignIn::new(sign.target));
        true
    }

    /// The host ended the sign-in on `agent_id` as cancelled.
    pub(crate) fn accounts_agent_sign_cancelled(&mut self, agent_id: &str) {
        if let Some(sign) = self.active_agent_sign().filter(|sign| sign.agent_id.as_deref() == Some(agent_id)) {
            self.kill_sign_in_agent(agent_id);
            self.write_agent_sign(AgentSignIn::new(sign.target));
        }
    }

    /// A start the user cancelled answered: its agent stops, and a later start is left alone.
    pub(crate) fn accounts_stale_start(&mut self, target: &Target, method: &str, result: &Result<Option<Value>, WsError>) -> bool {
        if target.provider != Provider::Codex {
            return false;
        }
        let wanted = self.active_agent_sign().is_some_and(|sign| sign.target == *target && sign.method.as_deref() == Some(method) && sign.agent_id.is_none());
        if wanted {
            return false;
        }
        if let Some(agent_id) = result.as_ref().ok().and_then(Option::as_ref).and_then(|r| r["agentId"].as_str()) {
            self.kill_sign_in_agent(agent_id);
        }
        true
    }

    /// The row menu's Sign in or Sign in again.
    pub(crate) fn accounts_menu_sign_in(&mut self, target: Target, readiness: Readiness) {
        if target.provider == Provider::Codex && readiness == Readiness::Ready {
            self.accounts_ui.codex.confirm = Some(Confirm { target, again: true, busy: false, agent: None });
        } else {
            self.accounts_sign_in(target);
        }
    }

    /// A sign-in dialog opens or closes: nothing of an earlier one carries over.
    pub(crate) fn codex_sign_in_reset(&mut self) {
        self.accounts_ui.codex.replace = None;
        self.accounts_ui.codex.replacing = None;
        self.accounts_ui.codex.recovery = None;
    }

    fn codex_confirm_closed(&mut self) {
        if self.accounts_ui.codex.confirm.as_ref().is_some_and(|c| !c.busy) {
            self.accounts_ui.codex.confirm = None;
        }
    }

    pub(crate) fn codex_confirmed(&mut self) {
        let Some(confirm) = self.accounts_ui.codex.confirm.as_mut().filter(|c| !c.busy) else { return };
        let target = confirm.target.clone();
        if confirm.again {
            self.accounts_ui.codex.confirm = None;
            self.accounts_sign_in(target.clone());
            self.accounts_ui.codex.replace = Some(target);
            return;
        }
        confirm.busy = true;
        match self.provider_sign_in_config(Provider::Codex) {
            Ok(config) => {
                log::info!("[settings.Accounts] codex sign-out started");
                self.command(WsRequestType::StartCodexAccountLogin, json!({ "accountId": target.id, "config": config }), CodexCall::SignOutStart.pending());
            }
            Err(message) => self.codex_sign_out_ended(Err(message)),
        }
    }

    /// The temporary agent runs: sign in, or sign out first.
    pub(crate) fn accounts_authenticate(&mut self, target: &Target, agent_id: String, method: String) {
        if self.accounts_ui.codex.replace.as_ref() != Some(target) {
            return self.acp_step(Event::AuthenticateAgent(agent_id, method, None));
        }
        if !can_log_out(self, &agent_id) {
            self.kill_sign_in_agent(&agent_id);
            return self.accounts_agent_sign_failed(target, NO_LOGOUT.into());
        }
        log::info!("[settings.Accounts] codex signs out before it signs in again");
        self.accounts_ui.codex.replacing = Some(agent_id.clone());
        self.acp_step(Event::LogoutAgent(agent_id));
    }

    pub(crate) fn codex_sign_out_started(&mut self, result: Result<Option<Value>, WsError>) {
        let reply = match result {
            Ok(reply) => reply.unwrap_or_default(),
            Err(e) => return self.codex_sign_out_ended(Err(e.message)),
        };
        let Some(agent_id) = reply["agentId"].as_str().map(str::to_owned) else {
            return self.codex_sign_out_ended(Err("The host sent no sign-in agent.".into()));
        };
        let Some(confirm) = self.accounts_ui.codex.confirm.as_mut() else { return self.kill_sign_in_agent(&agent_id) };
        confirm.agent = Some(agent_id.clone());
        if let Ok(spawned) = serde_json::from_value(reply) {
            self.acp_step(Event::AgentSpawned(spawned));
        }
        if can_log_out(self, &agent_id) {
            self.acp_step(Event::LogoutAgent(agent_id));
        } else {
            self.codex_sign_out_ended(Err(NO_LOGOUT.into()));
        }
    }

    /// A `logout` answered. True when it was one of these flows.
    pub(crate) fn codex_logged_out(&mut self, agent_id: &str, outcome: Result<(), String>) -> bool {
        if self.accounts_ui.codex.confirm.as_ref().is_some_and(|c| c.agent.as_deref() == Some(agent_id)) {
            self.codex_sign_out_ended(outcome);
            return true;
        }
        let abandoned = &mut self.accounts_ui.codex.abandoned;
        if let Some(at) = abandoned.iter().position(|a| a == agent_id) {
            abandoned.remove(at);
            if outcome.is_ok() {
                self.accounts_ui.codex.replace = None;
                self.accounts_reload(Provider::Codex);
            }
            return true;
        }
        if self.accounts_ui.codex.replacing.as_deref() != Some(agent_id) {
            return false;
        }
        self.accounts_ui.codex.replacing = None;
        let Some(sign) = self.active_agent_sign().filter(|sign| sign.agent_id.as_deref() == Some(agent_id)) else { return true };
        match (outcome, sign.method) {
            (Ok(()), Some(method)) => {
                self.accounts_ui.codex.replace = None;
                self.accounts_reload(Provider::Codex);
                self.accounts_usage(Provider::Codex, true);
                self.acp_step(Event::AuthenticateAgent(agent_id.to_owned(), method, None));
            }
            (Ok(()), None) => {}
            (Err(message), _) => {
                log::warn!("[settings.Accounts] codex sign-out before a sign-in failed");
                self.kill_sign_in_agent(agent_id);
                self.accounts_agent_sign_failed(&sign.target, message);
            }
        }
        true
    }

    fn codex_sign_out_ended(&mut self, outcome: Result<(), String>) {
        let Some(confirm) = self.accounts_ui.codex.confirm.take() else { return };
        if let Some(agent_id) = &confirm.agent {
            self.kill_sign_in_agent(agent_id);
        }
        let name = confirm.target.name;
        match outcome {
            Ok(()) => {
                log::info!("[settings.Accounts] codex signed out");
                self.toasts.push(self.now, ToastKind::Success, format!("{name} is signed out"), None);
                self.accounts_reload(Provider::Codex);
                self.accounts_usage(Provider::Codex, true);
            }
            Err(message) => {
                log::warn!("[settings.Accounts] codex sign-out failed");
                self.toasts.push(self.now, ToastKind::Error, format!("Could not sign out of {name}"), Some(&message));
            }
        }
    }
}

/// Sign out in the menu of the built-in Codex account, which cannot be removed.
pub(crate) fn sign_out_item(menu: Menu, target: &Target, builtin: bool, readiness: Readiness) -> Menu {
    if target.provider != Provider::Codex || !builtin || readiness != Readiness::Ready {
        return menu;
    }
    let target = target.clone();
    menu.separator().item(MenuItem::new("Sign out").destructive().on_select(move |s: &mut State| {
        s.accounts_ui.menu = None;
        s.accounts_ui.codex.confirm = Some(Confirm { target: target.clone(), again: false, busy: false, agent: None });
    }))
}

pub(crate) fn confirm_dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(confirm) = &s.accounts_ui.codex.confirm else { return };
    let name = &confirm.target.name;
    let builtin = s.account_group(Provider::Codex).snapshot.as_ref().and_then(|list| find_account(list, &confirm.target.id)).is_some_and(|a| a["builtin"] == json!(true));
    let shared = if builtin { " This also signs out the Codex CLI on this computer." } else { "" };
    let dialog = if confirm.again {
        ConfirmDialog::new(
            "codex-sign-in-again",
            format!("Sign in to {name} again?"),
            format!("Codex signs out of this account first. If you cancel after that, the account stays signed out.{shared}"),
        )
        .confirm_label("Continue")
    } else {
        ConfirmDialog::new("codex-sign-out", format!("Sign out of {name}?"), format!("Codex signs out of this account on this computer.{shared} Its chat history stays."))
            .variant(ConfirmVariant::Danger)
            .confirm_label("Sign out")
            .loading_label("Signing out…")
            .loading(confirm.busy)
    };
    dialog.open(true).on_cancel(|s: &mut State| s.codex_confirm_closed()).on_confirm(|s: &mut State| s.codex_confirmed()).build(t, layer);
}

#[cfg(test)]
#[path = "settings_accounts_codex_tests.rs"]
mod tests;
