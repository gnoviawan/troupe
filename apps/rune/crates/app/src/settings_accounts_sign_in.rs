//! The Codex and Antigravity account sign-in: the host starts a temporary agent for the
//! account, the client runs `authenticate` on it, and the agent stops when that ends. An
//! Antigravity sign-in counts only once a later account list shows the account signed in.
//! The user can cancel at any point; replies of a cancelled attempt are ignored. Codex
//! cancels through `codex`.

use std::collections::VecDeque;

use model::acp::{Effect, Event, Killer};
use model::settings::account_chip::find_account;
use model::settings::accounts::{Provider, Readiness};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::{Step, codex};
use crate::State;
use crate::settings_accounts::{AccountsCall, AgentSignIn, Target, sign_in_config_id, sign_in_start};
use crate::sync::Pending;

pub(super) const GOOGLE: &str = "oauth-personal";
pub(super) const ENTERPRISE: &str = "oauth-business";
/// How long one attempt may run, in seconds: a little over the host's own 10 minutes.
const DEADLINE_S: f64 = 660.0;
/// The start of the host's refusal when it finds no Antigravity agent.
pub(super) const NOT_INSTALLED: &str = "The Antigravity agent is not installed";
const UNCONFIRMED: &str = "Troupe could not confirm the sign-in. Try again.";
const TIMED_OUT: &str = "The sign-in took too long and stopped. Try again.";
const NOT_ADVERTISED: &str = "Cannot sign in: this authentication method is no longer advertised.";
/// Cancelled agents whose late `authenticate` reply is still expected.
const MAX_CANCELLED: usize = 16;

/// What the sign-in flow keeps across dialogs.
#[derive(Default)]
pub struct SignInBook {
    /// The number of the last attempt.
    attempts: u64,
    /// Agents of cancelled attempts whose `authenticate` has not answered.
    cancelled: VecDeque<String>,
    /// The methods the old Antigravity server advertised, with the config that started it.
    advertised: Option<(Value, Vec<String>)>,
}

/// The parts of an [`AgentSignIn`] beyond the method pick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// Names this attempt, so a reply of an earlier one is ignored.
    pub attempt: u64,
    /// When the client gives up on the attempt.
    pub deadline: f64,
    /// The account was signed in when the dialog opened: the attempt signs it out first.
    pub again: bool,
    /// `logout_agent` is out.
    pub signing_out: bool,
    /// Before the agent starts: the code flow was asked for. After: the host runs it.
    pub link: bool,
    /// The pasted code reached the host.
    pub code_sent: bool,
    /// `authenticate` succeeded; a list read numbered above this confirms it.
    pub confirm_after: Option<u64>,
    /// The old server starts early, to tell which methods it offers.
    pub probe: Option<Probe>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Probe {
    Starting,
    /// The spawn reply of the agent that waits for a pick.
    Held(Value),
}

fn advertised(reply: &Value) -> Vec<String> {
    reply
        .get("authMethods")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .map(|id| id.trim().to_owned())
        .collect()
}

fn agent_of(reply: &Value) -> Option<String> {
    reply.get("agentId").and_then(Value::as_str).map(str::to_owned)
}

/// Whether launch args start the Antigravity CLI (`agy acp`). The old server takes no `acp`.
fn is_cli(first_arg: Option<&str>) -> bool {
    first_arg == Some("acp")
}

fn config_is_cli(config: &Value) -> bool {
    is_cli(config.pointer("/args/0").and_then(Value::as_str))
}

impl State {
    /// The active Codex or Antigravity sign-in, whether it is a row's own dialog or
    /// the Add account flow's sign-in step.
    pub(crate) fn active_agent_sign(&self) -> Option<AgentSignIn> {
        self.active_agent_sign_ref().cloned()
    }

    fn active_agent_sign_ref(&self) -> Option<&AgentSignIn> {
        if let Some(sign) = &self.accounts_ui.sign_in {
            return Some(sign);
        }
        match self.accounts_ui.add.as_ref().map(|flow| &flow.step) {
            Some(Step::AgentSigning(sign)) => Some(sign),
            _ => None,
        }
    }

    /// The sign-in that runs on `agent_id`.
    pub(crate) fn account_sign_in_of(&self, agent_id: &str) -> Option<&AgentSignIn> {
        self.active_agent_sign_ref().filter(|sign| sign.agent_id.as_deref() == Some(agent_id))
    }

    pub(crate) fn write_agent_sign(&mut self, next: AgentSignIn) {
        if self.accounts_ui.sign_in.as_ref().is_some_and(|sign| sign.target == next.target) {
            self.accounts_ui.sign_in = Some(next);
            return;
        }
        if let Some(flow) = &mut self.accounts_ui.add
            && matches!(&flow.step, Step::AgentSigning(sign) if sign.target == next.target)
        {
            flow.step = Step::AgentSigning(next);
        }
    }

    fn next_sign_in_attempt(&mut self) -> u64 {
        self.accounts_ui.sign_ins.attempts += 1;
        self.accounts_ui.sign_ins.attempts
    }

    fn sign_in_attempt(&self, attempt: u64) -> Option<AgentSignIn> {
        self.active_agent_sign_ref().filter(|sign| sign.run.attempt == attempt).cloned()
    }

    /// A fresh sign-in for `target`, at its method pick.
    pub(super) fn new_agent_sign(&mut self, target: Target) -> AgentSignIn {
        let mut sign = AgentSignIn::new(target);
        if sign.target.provider != Provider::Antigravity {
            return sign;
        }
        let g = self.account_group(Provider::Antigravity);
        sign.run.again = g
            .snapshot
            .as_ref()
            .and_then(|snapshot| find_account(snapshot, &sign.target.id))
            .is_some_and(|account| Readiness::of(account, g.usage.get(&sign.target.id)) == Readiness::Ready);
        if let Some(config) = self.old_antigravity_config()
            && self.old_antigravity_methods(&config).is_none()
        {
            log::info!("[settings.Accounts] antigravity sign-in reads the methods of the old server");
            sign.run.attempt = self.next_sign_in_attempt();
            sign.run.probe = Some(Probe::Starting);
            let payload = sign_in_payload(&sign.target, Some(config), !self.host_is_local());
            self.command(
                WsRequestType::StartAntigravityAccountLogin,
                payload,
                Pending::Accounts(AccountsCall::LoginStart(sign.target.clone(), sign.run.attempt)),
            );
        }
        sign
    }

    /// The saved Antigravity config when it starts the old server.
    fn old_antigravity_config(&self) -> Option<Value> {
        self.provider_sign_in_config(Provider::Antigravity).ok().filter(|config| !config_is_cli(config))
    }

    /// What the old server of `config` advertises, once an agent of it has run.
    fn old_antigravity_methods(&self, config: &Value) -> Option<Vec<String>> {
        if let Some((known, methods)) = &self.accounts_ui.sign_ins.advertised
            && known == config
        {
            return Some(methods.clone());
        }
        let acp = &self.session.chat.acp;
        let id = sign_in_config_id(Provider::Antigravity);
        acp.config_to_live_agent
            .iter()
            .filter(|(key, _)| key.split('\0').next() == Some(id))
            .filter_map(|(_, agent)| acp.agents.get(agent.as_str()?))
            .map(advertised)
            .find(|methods| !methods.is_empty())
    }

    /// The methods a sign-in offers. The separate Gemini Enterprise method stays only for
    /// an old server that advertises it.
    pub(super) fn offered_sign_in_methods(&self, p: Provider) -> Vec<(&'static str, &'static str)> {
        let enterprise = || {
            self.old_antigravity_config()
                .and_then(|config| self.old_antigravity_methods(&config))
                .is_some_and(|methods| methods.iter().any(|m| m == ENTERPRISE))
        };
        codex::ordered_methods(self, p).into_iter().filter(|(id, _)| *id != ENTERPRISE || enterprise()).collect()
    }

    /// Whether a local host offers the code flow beside the browser sign-in.
    pub(super) fn offers_code_sign_in(&self, p: Provider) -> bool {
        p == Provider::Antigravity && self.host_is_local() && !self.antigravity_is_old()
    }

    /// Whether the agent an Antigravity sign-in starts is known to be the old server.
    pub(super) fn antigravity_is_old(&self) -> bool {
        match self.provider_sign_in_config(Provider::Antigravity) {
            Ok(config) => !config_is_cli(&config),
            Err(_) => self
                .antigravity_catalog_config()
                .is_some_and(|config| !is_cli(config.args.first().map(String::as_str))),
        }
    }

    /// A method button of the Codex or Antigravity sign-in step.
    pub(crate) fn accounts_pick_sign_in_method(&mut self, method: String) {
        let code = !self.host_is_local();
        self.begin_agent_sign_in(method, code);
    }

    /// "Sign in with a code" on a local host.
    pub(crate) fn accounts_pick_code_sign_in(&mut self) {
        if self.active_agent_sign_ref().is_some_and(|sign| self.offers_code_sign_in(sign.target.provider)) {
            self.begin_agent_sign_in(GOOGLE.to_owned(), true);
        }
    }

    /// Whether a host that is not known to be local offers the browser sign-in beside the
    /// code flow. Only the browser sign-in covers Gemini Enterprise.
    pub(super) fn offers_host_browser_sign_in(&self, p: Provider) -> bool {
        p == Provider::Antigravity && !self.host_is_local() && !self.antigravity_is_old()
    }

    pub(crate) fn accounts_pick_host_browser_sign_in(&mut self) {
        if self.active_agent_sign_ref().is_some_and(|sign| self.offers_host_browser_sign_in(sign.target.provider)) {
            self.begin_agent_sign_in(GOOGLE.to_owned(), false);
        }
    }

    fn begin_agent_sign_in(&mut self, method: String, code: bool) {
        let Some(mut sign) = self.active_agent_sign() else {
            return;
        };
        let target = sign.target.clone();
        let p = target.provider;
        if sign.running() || !self.offered_sign_in_methods(p).iter().any(|(id, _)| *id == method) {
            return;
        }
        let Some(kind) = sign_in_start(p) else {
            return;
        };
        let probe = sign.run.probe.take();
        let attempt = if probe == Some(Probe::Starting) { sign.run.attempt } else { self.next_sign_in_attempt() };
        let link = p == Provider::Antigravity && code;
        sign.method = Some(method);
        sign.started = false;
        sign.error = None;
        sign.run = Run { attempt, deadline: self.now + DEADLINE_S, again: sign.run.again, link, ..Run::default() };
        self.write_agent_sign(sign);
        log::info!("[settings.Accounts] {} sign-in started (code flow asked: {link})", p.id());
        match probe {
            Some(Probe::Starting) => return,
            Some(Probe::Held(reply)) => {
                if agent_of(&reply).is_some_and(|id| self.session.chat.acp.agents.contains_key(&id)) {
                    return self.accounts_login_started(target, attempt, Ok(Some(reply)));
                }
            }
            None => {}
        }
        let config = match self.provider_sign_in_config(p) {
            Ok(config) => Some(config),
            // The host finds the installed Antigravity agent itself.
            Err(_) if p == Provider::Antigravity => None,
            Err(message) => return self.accounts_agent_sign_failed(&target, message),
        };
        let payload = sign_in_payload(&target, config, link);
        self.command(kind, payload, Pending::Accounts(AccountsCall::LoginStart(target, attempt)));
    }

    /// Put a failed attempt back at the row dialog's method pick, or at the Add
    /// flow's failed step (`onFailed` in the React provider wiring).
    pub(crate) fn accounts_agent_sign_failed(&mut self, target: &Target, message: String) {
        if let Some(sign) = self.accounts_ui.sign_in.as_mut().filter(|sign| sign.target == *target) {
            *sign = AgentSignIn { error: Some(message), ..idle(sign) };
            return;
        }
        if let Some(flow) = &mut self.accounts_ui.add
            && flow.account.as_ref() == Some(target)
        {
            flow.step = Step::Failed(message);
        }
    }

    /// The sign-in agent started: register it as a spawn reply, then run the
    /// picked authenticate method through the acp model.
    pub(super) fn accounts_login_started(&mut self, target: Target, attempt: u64, result: Result<Option<Value>, WsError>) {
        let reply = result
            .map_err(|e| e.message)
            .and_then(|reply| reply.filter(|r| agent_of(r).is_some()).ok_or_else(|| "The host sent no sign-in agent.".to_owned()));
        if target.provider == Provider::Antigravity
            && let (Ok(reply), Some(config)) = (&reply, self.old_antigravity_config())
        {
            let methods = advertised(reply);
            if !methods.is_empty() {
                self.accounts_ui.sign_ins.advertised = Some((config, methods));
            }
        }
        let Some(mut sign) = self.sign_in_attempt(attempt) else {
            log::info!("[settings.Accounts] {} sign-in agent of a cancelled attempt stops", target.provider.id());
            if let Some(agent_id) = reply.ok().as_ref().and_then(agent_of) {
                if target.provider == Provider::Codex {
                    self.kill_sign_in_agent(&agent_id);
                } else {
                    self.stop_sign_in_agent(&agent_id);
                }
            }
            return;
        };
        let probing = sign.run.probe.take() == Some(Probe::Starting);
        let reply = match reply {
            Ok(reply) => reply,
            Err(_) if probing => {
                // The pick starts an agent again and shows why it failed.
                log::warn!("[settings.Accounts] the old Antigravity server did not start to tell its methods");
                return self.write_agent_sign(sign);
            }
            Err(message) => {
                log::warn!("[settings.Accounts] {} sign-in agent did not start", target.provider.id());
                return self.accounts_agent_sign_failed(&target, message);
            }
        };
        let agent_id = agent_of(&reply).unwrap_or_default();
        let Ok(spawned) = serde_json::from_value::<model::acp::agents::AgentSpawnedEvent>(reply.clone()) else {
            self.kill_sign_in_agent(&agent_id);
            if probing {
                return self.write_agent_sign(sign);
            }
            return self.accounts_agent_sign_failed(&target, "The host sent an unreadable sign-in agent.".into());
        };
        if probing {
            self.acp_step(Event::AgentSpawned(spawned));
            sign.run.probe = Some(Probe::Held(reply));
            return self.write_agent_sign(sign);
        }
        let Some(method) = sign.method.clone() else {
            return self.kill_sign_in_agent(&agent_id);
        };
        sign.run.link = reply.get("link") == Some(&Value::Bool(true));
        // The acp model rejects a method the agent does not advertise without a
        // host round-trip; catch that here so the temporary agent still stops
        // and the dialog returns to its pick.
        let methods = advertised(&reply);
        let method = codex::offered_method(target.provider, &method, &methods.iter().map(String::as_str).collect::<Vec<_>>());
        if !methods.is_empty() && !methods.contains(&method) {
            self.kill_sign_in_agent(&agent_id);
            return self.accounts_agent_sign_failed(&target, NOT_ADVERTISED.into());
        }
        self.acp_step(Event::AgentSpawned(spawned));
        sign.method = Some(method.clone());
        sign.agent_id = Some(agent_id.clone());
        sign.started = true;
        sign.run.deadline = self.now + DEADLINE_S;
        let can_sign_out = reply.pointer("/capabilities/auth/logout").is_some_and(|v| !v.is_null());
        // An old server without `logout` signs in again as it did before.
        let again = sign.run.again && (can_sign_out || self.old_antigravity_config().is_none());
        if sign.run.again && !again {
            log::info!("[settings.Accounts] the old Antigravity server has no sign-out; signing in over it");
            sign.run.again = false;
        }
        sign.run.signing_out = again;
        self.write_agent_sign(sign);
        if again {
            log::info!("[settings.Accounts] {} sign-in signs the current login out first", target.provider.id());
            self.command(
                WsRequestType::LogoutAgent,
                json!({ "agentId": agent_id }),
                Pending::Accounts(AccountsCall::Logout(attempt)),
            );
            return;
        }
        self.accounts_authenticate(&target, agent_id, method);
    }

    /// The current login is signed out: the new sign-in starts.
    pub(super) fn accounts_signed_out(&mut self, attempt: u64, result: Result<Option<Value>, WsError>) {
        let Some(mut sign) = self.sign_in_attempt(attempt).filter(|sign| sign.run.signing_out) else {
            return;
        };
        let (Some(agent_id), Some(method)) = (sign.agent_id.clone(), sign.method.clone()) else {
            return;
        };
        let target = sign.target.clone();
        if let Err(e) = result {
            log::warn!("[settings.Accounts] {} sign-out before a new sign-in failed: {}", target.provider.id(), e.code);
            self.kill_sign_in_agent(&agent_id);
            let message = format!("Troupe could not sign out the current login: {}", e.message);
            return self.accounts_agent_sign_failed(&target, message);
        }
        sign.run.again = false;
        sign.run.signing_out = false;
        sign.run.deadline = self.now + DEADLINE_S;
        self.write_agent_sign(sign);
        self.accounts_reload(target.provider);
        self.acp_step(Event::AuthenticateAgent(agent_id, method, None));
    }

    /// Stop the temporary sign-in agent, as the React flow's `finally` does.
    pub(crate) fn kill_sign_in_agent(&mut self, agent_id: &str) {
        self.run_agent_command(Effect::KillAgent { agent_id: agent_id.to_owned(), by: Killer::Quiet });
    }

    /// Stop a sign-in agent at once, without waiting behind its `authenticate`.
    fn stop_sign_in_agent(&mut self, agent_id: &str) {
        self.acp_step(Event::ClearPendingSignIn(agent_id.to_owned()));
        let effect = Effect::KillAgent { agent_id: agent_id.to_owned(), by: Killer::Quiet };
        self.command(
            WsRequestType::KillAgent,
            json!({ "agentId": agent_id, "cancelSignIn": true }),
            Pending::Agent(Box::new(effect)),
        );
    }

    /// End whatever `sign` runs on the host. Its later replies find no attempt.
    fn abandon_agent_sign(&mut self, sign: &AgentSignIn) {
        if let Some(Probe::Held(reply)) = &sign.run.probe
            && let Some(agent_id) = agent_of(reply)
        {
            self.kill_sign_in_agent(&agent_id);
        }
        let Some(agent_id) = &sign.agent_id else {
            return;
        };
        if !sign.run.signing_out {
            let cancelled = &mut self.accounts_ui.sign_ins.cancelled;
            if cancelled.len() >= MAX_CANCELLED {
                cancelled.pop_front();
            }
            cancelled.push_back(agent_id.clone());
        }
        self.stop_sign_in_agent(agent_id);
    }

    /// The user's Cancel of a running sign-in, or the close of an idle one.
    pub(super) fn release_agent_sign(&mut self, sign: &AgentSignIn) {
        self.abandon_agent_sign(sign);
        if sign.running() {
            log::info!("[settings.Accounts] {} sign-in cancelled", sign.target.provider.id());
            // The sign-in may have finished on the host just before the cancel.
            self.accounts_reload(sign.target.provider);
        }
    }

    /// Cancel in the Add flow while a sign-in runs: back to the method pick.
    pub(super) fn accounts_cancel_add_sign_in(&mut self) {
        let Some(Step::AgentSigning(sign)) = self.accounts_ui.add.as_ref().map(|flow| flow.step.clone()) else {
            return;
        };
        if !sign.running() || codex::cancellable(&sign) {
            return self.accounts_close_add();
        }
        self.release_agent_sign(&sign);
        let next = idle(&sign);
        self.write_agent_sign(next);
    }

    /// A dismissed code prompt of an account sign-in cancels that sign-in. False when
    /// `agent_id` runs none.
    pub(crate) fn accounts_cancel_sign_in_of(&mut self, agent_id: &str) -> bool {
        if self.account_sign_in_of(agent_id).is_none() {
            return false;
        }
        if self.accounts_ui.sign_in.is_some() {
            self.accounts_close_sign_in();
        } else {
            self.accounts_cancel_add_sign_in();
        }
        true
    }

    /// The host took the pasted code; `authenticate` settles next.
    pub(crate) fn accounts_code_sent(&mut self, agent_id: &str) {
        if let Some(mut sign) = self.account_sign_in_of(agent_id).cloned() {
            sign.run.code_sent = true;
            self.write_agent_sign(sign);
        }
    }

    /// Whether `agent_id` belongs to a cancelled sign-in that still owes a reply.
    pub(crate) fn accounts_sign_in_cancelled(&self, agent_id: &str) -> bool {
        self.accounts_ui.sign_ins.cancelled.iter().any(|id| id == agent_id)
    }

    /// A prompt a cancelled sign-in raised late goes unseen.
    pub(crate) fn drop_cancelled_sign_in_prompts(&mut self) {
        if self.accounts_ui.sign_ins.cancelled.is_empty() {
            return;
        }
        let acp = &mut self.session.chat.acp;
        for id in &self.accounts_ui.sign_ins.cancelled {
            acp.pending_sign_in.remove(id);
            acp.auto_open_browser_url.remove(id);
        }
    }

    /// The client deadline of a running Antigravity sign-in. Returns whether it passed, or
    /// when it will.
    pub(crate) fn accounts_sign_in_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let Some(sign) = self.active_agent_sign_ref().filter(|sign| sign.running() && sign.target.provider == Provider::Antigravity) else {
            return (false, None);
        };
        if sign.run.deadline > now {
            return (false, Some(sign.run.deadline));
        }
        let sign = sign.clone();
        log::warn!("[settings.Accounts] {} sign-in passed its deadline", sign.target.provider.id());
        self.abandon_agent_sign(&sign);
        let message = if sign.run.confirm_after.is_some() { UNCONFIRMED } else { TIMED_OUT };
        self.accounts_agent_sign_failed(&sign.target, message.into());
        self.accounts_reload(sign.target.provider);
        (true, None)
    }

    /// The authenticate round-trip ended. Success closes a row sign-in and
    /// completes an Add flow; failure returns the row dialog to its method pick.
    pub(crate) fn accounts_agent_auth_settled(&mut self, agent_id: &str, outcome: Result<(), String>) -> bool {
        let cancelled = &mut self.accounts_ui.sign_ins.cancelled;
        if let Some(at) = cancelled.iter().position(|id| id == agent_id) {
            cancelled.remove(at);
            log::info!("[settings.Accounts] ignored the reply of a cancelled sign-in");
            return true;
        }
        let Some(mut sign) = self.account_sign_in_of(agent_id).cloned() else {
            return false;
        };
        let target = sign.target.clone();
        self.kill_sign_in_agent(agent_id);
        match outcome {
            Ok(()) if target.provider == Provider::Antigravity => {
                log::info!("[settings.Accounts] antigravity sign-in answered; confirming it");
                sign.agent_id = None;
                sign.run.confirm_after = Some(self.account_group(target.provider).list_asked);
                sign.run.deadline = self.now + DEADLINE_S;
                self.write_agent_sign(sign);
                self.accounts_reload(target.provider);
            }
            Ok(()) => self.accounts_agent_signed_in(&target, false),
            Err(message) => self.accounts_agent_sign_failed(&target, message),
        }
        true
    }

    /// A list read answered. One issued after a sign-in's `authenticate` settles that sign-in.
    pub(crate) fn accounts_sign_in_listed(&mut self, p: Provider, seq: u64, read: bool) {
        let Some(sign) = self
            .active_agent_sign_ref()
            .filter(|sign| sign.target.provider == p && sign.run.confirm_after.is_some_and(|after| seq > after))
        else {
            return;
        };
        let target = sign.target.clone();
        // The list alone decides: a usage read held from before the sign-in is older.
        let confirmed = read
            && self
                .account_group(p)
                .snapshot
                .as_ref()
                .and_then(|snapshot| find_account(snapshot, &target.id))
                .is_some_and(|account| Readiness::of(account, None) == Readiness::Ready);
        if confirmed {
            self.accounts_agent_signed_in(&target, true);
        } else {
            log::warn!("[settings.Accounts] {} sign-in was not confirmed (list read: {read})", p.id());
            self.accounts_agent_sign_failed(&target, UNCONFIRMED.into());
        }
    }

    fn accounts_agent_signed_in(&mut self, target: &Target, listed: bool) {
        log::info!("[settings.Accounts] {} sign-in finished", target.provider.id());
        let row = self.accounts_ui.sign_in.as_ref().is_some_and(|active| active.target == *target);
        if row {
            self.accounts_ui.sign_in = None;
        } else if let Some(flow) = self.accounts_ui.add.as_mut().filter(|flow| flow.account.as_ref() == Some(target)) {
            flow.step = Step::Done;
        } else {
            return;
        }
        if !listed {
            self.accounts_reload(target.provider);
        }
        self.accounts_usage(target.provider, true);
        if row {
            self.toasts.push(self.now, ui::overlay::ToastKind::Success, format!("{} is signed in", target.name), None);
            self.recovery_signed_in(target);
        }
    }
}

fn sign_in_payload(target: &Target, config: Option<Value>, link: bool) -> Value {
    let mut payload = json!({ "accountId": target.id });
    if let Some(config) = config {
        payload["config"] = config;
    }
    if link {
        payload["link"] = json!(true);
    }
    payload
}

/// `sign` back at its method pick, with no attempt.
fn idle(sign: &AgentSignIn) -> AgentSignIn {
    AgentSignIn { run: Run { again: sign.run.again, ..Run::default() }, ..AgentSignIn::new(sign.target.clone()) }
}
