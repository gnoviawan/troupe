//! Poll Codex accounts every 4 s and restart open Codex agents when `codex login`
//! or `codex logout` changes outside Troupe (`CodexCliAuthSync`).

use model::acp::codex_auth::{self, Action, AuthState};
use model::acp::{Event, PrepareOptions, PrepareRequest};
use serde_json::Value;
use std::collections::BTreeMap;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

const POLL_S: f64 = 4.0;

#[derive(Default)]
pub struct CodexAuth {
    next: Option<f64>,
    baselines: BTreeMap<String, AuthState>,
    inflight: bool,
}

impl State {
    /// The poll. It starts once a Codex agent is configured and keeps running.
    pub(crate) fn codex_auth_tick(&mut self, now: f64) -> Option<f64> {
        let has_codex = self
            .session.composer
            .agents
            .iter()
            .any(|agent| codex_auth::is_codex_config(&agent.raw));
        if !has_codex {
            self.codex_auth.next = None;
            return None;
        }
        if self.codex_auth.inflight {
            return None;
        }
        if self.codex_auth.next.is_none() {
            self.codex_auth.next = Some(now);
        }
        if self.codex_auth.next.is_some_and(|at| at <= now) {
            self.codex_auth.inflight = true;
            self.call(
                WsRequestType::ListCodexAccounts,
                serde_json::json!({}),
                Pending::CodexAuth,
            );
            return None;
        }
        self.codex_auth.next
    }

    /// A new link never answers a list that was already in flight, so the next tick asks again.
    pub(crate) fn codex_auth_reconnected(&mut self) {
        self.codex_auth.inflight = false;
        self.codex_auth.next = None;
    }

    pub(crate) fn codex_auth_listed(&mut self, result: Result<Option<Value>, WsError>) {
        self.codex_auth.inflight = false;
        self.codex_auth.next = Some(self.now + POLL_S);
        let snapshot = match result {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => return,
            Err(error) => {
                log::warn!(
                    "[acp.codexCliAuth] Codex account list failed: {}",
                    error.message
                );
                return;
            }
        };
        let live: Vec<(String, String)> = self
            .session.chat
            .acp
            .config_to_live_agent
            .iter()
            .filter_map(|(key, agent)| agent.as_str().map(|id| (key.clone(), id.to_owned())))
            .collect();
        let sessions: Vec<(String, String)> = self
            .session.chat
            .acp
            .sessions
            .iter()
            .map(|(id, session)| (id.clone(), session.agent_id.clone()))
            .collect();
        let homes = |id: &str| self.codex_home(id);
        let groups = codex_auth::groups(
            &live,
            &sessions,
            &snapshot,
            |id| self.codex_config(id),
            homes,
        );
        let has_auth_error = self
            .session.chat
            .acp
            .prepare_chat_errors
            .iter()
            .any(|(key, error)| {
                self.codex_config(key.split('\0').next().unwrap_or_default())
                    && error.get("category").and_then(Value::as_str) == Some("auth")
            });
        let auth_busy = self
            .accounts_ui
            .sign_in
            .as_ref()
            .is_some_and(|sign| sign.running());
        let accounts = snapshot
            .get("accounts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (account_id, group) in groups {
            let account = accounts
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(account_id.as_str()));
            let Some(next) = codex_auth::auth_state(account) else {
                continue;
            };
            let previous = self.codex_auth.baselines.get(&account_id).copied();
            let (recorded, action) = codex_auth::decision(
                previous,
                next,
                auth_busy,
                !group.agent_ids.is_empty(),
                has_auth_error,
            );
            if let Some(recorded) = recorded {
                self.codex_auth
                    .baselines
                    .insert(account_id.clone(), recorded);
            }
            if action == Action::None {
                continue;
            }
            log::info!(
                "[acp.codexCliAuth] a Codex login changed to {next:?}; restarting the Codex agent"
            );
            for agent_id in &group.agent_ids {
                self.acp_step(Event::KillAgent(agent_id.clone()));
            }
            if action == Action::Logout {
                for session_id in &group.session_ids {
                    if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) {
                        session.last_error = Some(Some(codex_auth::SIGNED_OUT.to_owned()));
                        // It told of the error before this one.
                        session.last_error_data = None;
                    }
                }
                for session_id in &group.session_ids {
                    let tab = format!("chat-{session_id}");
                    if let Some(pane) =
                        model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab)
                        && pane.active_tab_id.as_deref() == Some(tab.as_str())
                    {
                        let pane_id = pane.id.clone();
                        self.session.workspace.show_launcher(&pane_id);
                        break;
                    }
                }
            }
            let mut seen = std::collections::BTreeSet::new();
            for restart in &group.restarts {
                let key = format!("{}\0{}", restart.project_id, restart.cwd);
                if !seen.insert(key) {
                    continue;
                }
                let request = PrepareRequest(
                    restart.config_id.clone(),
                    restart.cwd.clone(),
                    None,
                    Some(restart.project_id.clone()),
                    Some(PrepareOptions { silent: true }),
                );
                self.acp_step(Event::PrepareChat(request));
            }
        }
    }

    fn codex_config(&self, id: &str) -> bool {
        self.session.composer
            .agents
            .iter()
            .any(|agent| agent.id == id && codex_auth::is_codex_config(&agent.raw))
            || codex_auth::is_codex_config(&serde_json::json!({ "id": id }))
    }

    fn codex_home(&self, id: &str) -> Option<String> {
        if let Some(project) = id.strip_prefix("project:") {
            return self
                .session.projects
                .store
                .projects
                .iter()
                .find(|p| p.id == project)
                .and_then(|p| {
                    p.client
                        .env_vars
                        .as_ref()?
                        .iter()
                        .find(|item| item.key == "CODEX_HOME")
                        .map(|item| item.value.clone())
                });
        }
        self.session.composer
            .agents
            .iter()
            .find(|agent| agent.id == id)
            .and_then(|agent| {
                agent
                    .raw
                    .get("env")
                    .and_then(|env| env.get("CODEX_HOME"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
    }
}
