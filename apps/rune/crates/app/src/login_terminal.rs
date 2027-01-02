//! The terminal sign-in method's login terminal (`use-agent-sign-in.ts` `runTerminalAuth`,
//! `spawn-acp-login-terminal.ts`, `login-terminal-sign-in-store.ts`): the agent's own binary
//! with the method's args and env opens as a terminal tab in the composer's folder, so its
//! login TUI runs interactively. Its exit drives the sign-in (`model::login_terminal`): exit 0
//! reconnects (the old process is detached, so a fresh one initializes with the new
//! credentials; no `authenticate`, #2951) and reads the agent's models again, any other exit is
//! a toast.
//! The record lives here, not in the selector, so closing the picker never drops it.
//!
//! The terminal store (`terminal.rs`) keeps each session's exit, so the tick below reads it from
//! there: an exit that lands before this client noticed the spawn is still seen, and a tab
//! closed before its process ended is dropped. The login PTY is the one in the reply to the
//! run's own `spawn` call (`login_terminal_spawn_replied`), never inferred from other sessions.

use std::collections::BTreeMap;

use client::CallId;
use model::login_terminal::{LoginTerminals, Step};
use model::terminal::{DEFAULT_SIZE, Status};
use serde_json::Value;
use troupe_protocol::terminal::{TerminalKind, TerminalSpawnOptions, WebTerminalRequestType};

use crate::State;
use crate::composer::Host;

/// A login terminal's pending spawn and where its sign-in came from.
struct Run {
    /// The picker the press came from, to read the agent's models again after the sign-in.
    host: Host,
    config_id: String,
    /// The `spawn` call.
    call: CallId,
    /// The PTY its successful reply opened; none until then, and none after a failed reply.
    pty: Option<String>,
}

/// The running login terminals and what their sign-ins need.
#[derive(Default)]
pub struct LoginTerminalUi {
    signs: LoginTerminals,
    runs: BTreeMap<String, Run>,
    opencode: opencode::Runs,
}

impl LoginTerminalUi {
    /// The method whose login terminal runs for `agent_id` (shown as signing in).
    pub(crate) fn method_of(&self, agent_id: &str) -> Option<&str> {
        self.signs.method_of(agent_id)
    }
}

/// `resolveAgentEnv`: a value `$NAME` reads the surrounding env's `NAME`; empty values drop.
fn resolve_agent_env(agent_env: Option<&Value>, surrounding: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, raw) in agent_env.and_then(Value::as_object).into_iter().flatten() {
        if key.trim().is_empty() {
            continue;
        }
        let raw = raw.as_str().unwrap_or_default();
        let value = match raw.strip_prefix('$') {
            Some(name) => surrounding.get(name).cloned().unwrap_or_default(),
            None => raw.to_owned(),
        };
        if !value.is_empty() {
            out.insert(key.clone(), value);
        }
    }
    out
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

impl State {
    /// A terminal method pressed (`runTerminalAuth`): its login terminal opens, once per agent.
    pub(crate) fn login_terminal_begin(&mut self, host: &Host, config_id: &str, agent_id: &str, method: &Value) {
        let Some(config) = self.session.composer.agents.iter().find(|a| a.id == config_id).map(|a| (a.name.clone(), a.raw.clone())) else {
            self.toast_error("Agent is not connected. Use Retry to reconnect, then sign in again.", "");
            return;
        };
        let (name, raw) = config;
        let cwd = self.selector_ctx(host).cwd;
        let Some(project) = self.project_of(host).filter(|_| !cwd.is_empty()) else {
            // A login terminal is a tab in a project's pane, run in its folder.
            self.toast_error(&format!("{name} signs in from a terminal, which needs a project. Sign in from a chat in a project first."), "");
            return;
        };
        self.login_terminal_open(host, config_id, agent_id, method, (name, raw), (project, cwd));
    }

    fn login_terminal_open(&mut self, host: &Host, config_id: &str, agent_id: &str, method: &Value, (name, raw): (String, Value), (project, cwd): (String, String)) {
        let method_id = method.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        if !self.agent_auth.login.signs.begin(agent_id, &method_id, &name) {
            return log::info!("[agent-auth] a login terminal for the agent is already open; not opening another");
        }
        let program = raw.get("command").and_then(Value::as_str).unwrap_or_default().to_owned();
        // `AuthMethodTerminal.args` are appended to the agent's configured argv.
        let mut args = strings(raw.get("args"));
        args.extend(strings(method.get("args")));
        // Project env, then the agent config's env, then the method's own (it is the auth flow's
        // contract and wins).
        // The project's env as ordinary terminals get it: a loaded secret is resolved and an
        // unloaded `[REDACTED]` placeholder is left out, so it is neither sent nor copied by `$NAME`.
        let mut env = self.session.projects.store.projects.iter().find(|p| p.id == project).map(|p| crate::palette_launch::project_env(self, p)).unwrap_or_default();
        let agent_env = resolve_agent_env(raw.get("env"), &env);
        env.extend(agent_env);
        for (key, value) in method.get("env").and_then(Value::as_object).into_iter().flatten() {
            if let Some(value) = value.as_str() {
                env.insert(key.clone(), value.to_owned());
            }
        }
        let (cols, rows) = DEFAULT_SIZE;
        let options = TerminalSpawnOptions {
            cwd: Some(cwd),
            program: Some(program.clone()),
            args: Some(args),
            env: (!env.is_empty()).then_some(env),
            cols: Some(cols),
            rows: Some(rows),
            kind: Some(TerminalKind::Shell),
            project_id: Some(project.clone()),
            ..TerminalSpawnOptions::default()
        };
        let payload = serde_json::to_value(options).unwrap_or(Value::Null);
        let call = self.session.terms.ledgered_request(WebTerminalRequestType::Spawn, payload);
        self.session.terms.sessions.spawn(call, &project, None);
        log::info!("[agent-auth] opening a login terminal for {agent_id} with method '{method_id}'");
        self.agent_auth.login.runs.insert(agent_id.to_owned(), Run { host: host.clone(), config_id: config_id.to_owned(), call, pty: None });
    }

    /// Each poll: a spawned login terminal gets its tab name and is watched; one that
    /// exited signs the agent in or toasts; one whose tab closed is dropped.
    pub(crate) fn login_terminal_tick(&mut self) {
        for agent_id in self.agent_auth.login.signs.opening() {
            let Some(run) = self.agent_auth.login.runs.get(&agent_id) else {
                self.agent_auth.login.signs.abandon(&agent_id);
                continue;
            };
            if self.session.terms.sessions.spawning.contains_key(&run.call) {
                continue;
            }
            // The reply is in: its PTY, or none when the spawn failed (the terminal link toasted
            // it). Another terminal opened meanwhile is never taken for it.
            match run.pty.clone() {
                Some(pty) => {
                    let name = self.agent_auth.login.signs.get(&agent_id).map(|s| s.agent_name.clone()).unwrap_or_default();
                    self.session.terms.names.insert(pty.clone(), format!("Sign in \u{2014} {name}"));
                    let exit = match self.session.terms.sessions.get(&pty).map(|s| &s.status) {
                        Some(Status::Exited { code }) => Some(*code),
                        _ => None,
                    };
                    log::info!("[agent-auth] the login terminal for {agent_id} opened as {pty}");
                    let step = self.agent_auth.login.signs.attach(&agent_id, &pty, exit);
                    self.login_terminal_step(&agent_id, step);
                }
                None => {
                    log::warn!("[agent-auth] the login terminal for {agent_id} did not open");
                    self.login_terminal_drop(&agent_id);
                }
            }
        }
        for (agent_id, pty) in self.agent_auth.login.signs.running() {
            match self.session.terms.sessions.get(&pty).map(|s| s.status.clone()) {
                Some(Status::Live) => {}
                Some(Status::Exited { code }) => {
                    log::info!("[agent-auth] the login terminal for {agent_id} exited with {code:?}");
                    let step = self.agent_auth.login.signs.exited(&agent_id, &pty, code);
                    self.login_terminal_step(&agent_id, step);
                }
                Some(Status::Lost { .. }) | None => {
                    log::info!("[agent-auth] the login terminal for {agent_id} closed before it finished");
                    self.login_terminal_drop(&agent_id);
                }
            }
        }
    }

    /// A `spawn` reply opened PTY `pty` for `call`: the login run that sent that call owns it.
    pub(crate) fn login_terminal_spawn_replied(&mut self, call: CallId, pty: &str) {
        if let Some(run) = self.agent_auth.login.runs.values_mut().find(|r| r.call == call) {
            run.pty = Some(pty.to_owned());
        }
    }

    fn login_terminal_drop(&mut self, agent_id: &str) {
        self.agent_auth.login.signs.abandon(agent_id);
        self.agent_auth.login.runs.remove(agent_id);
        self.agent_auth.login.opencode.forget(agent_id);
    }

    fn login_terminal_step(&mut self, agent_id: &str, step: Step) {
        match step {
            Step::Wait => {}
            Step::Failed { toast } => {
                log::warn!("[agent-auth] the login terminal for {agent_id} ended without a sign-in");
                self.agent_auth.login.runs.remove(agent_id);
                self.agent_auth.login.opencode.forget(agent_id);
                self.toast_error(&toast, "");
            }
            Step::SignedIn => self.login_terminal_signed_in(agent_id),
        }
    }

    /// The login terminal exited 0. ACP terminal auth: the client reconnects instead of sending
    /// `authenticate`, so the agent process that advertised the method is detached (its live
    /// chats keep it) and the agent is prepared again, which spawns and initializes a fresh one
    /// that reads the credentials the login wrote.
    fn login_terminal_signed_in(&mut self, agent_id: &str) {
        let Some(run) = self.agent_auth.login.runs.remove(agent_id) else { return };
        if let Some(asked) = self.agent_auth.login.opencode.take(agent_id) {
            return self.opencode_signed_in(asked, run.host, &run.config_id, run.pty);
        }
        let cwd = self.selector_ctx(&run.host).cwd;
        // The credential epoch moves first: a warm spawn that started before the login ended
        // then neither joins the next prepare nor keeps the reuse key.
        if let Some(project) = self.project_of(&run.host) {
            self.acp_step(model::acp::Event::RenewAgentCredentials(run.config_id.clone(), project));
        }
        if !cwd.is_empty() {
            self.session.chat.acp.detach_for_new_credentials(&run.config_id, &cwd);
        }
        log::info!("[agent-auth] signed in to {agent_id} through the login terminal; reconnecting with a fresh agent process");
        self.selector_setup_prepare(&run.host, &run.config_id, true);
    }
}

#[path = "opencode_sign_in.rs"]
pub(crate) mod opencode;

#[cfg(test)]
#[path = "login_terminal_tests.rs"]
mod tests;
