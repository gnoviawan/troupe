//! Poll Codex accounts every 4 s and restart open Codex agents when `codex login`
//! or `codex logout` changes outside Troupe (`CodexCliAuthSync`). The poll rests while no
//! managed Codex agent runs and no chat waits for a login.

use std::collections::BTreeMap;

use model::acp::codex_auth::{Action, AuthState, Restart};
use model::acp::codex_auth_watch::{self as watch, Mark, Scope, Watched};
use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::settings::accounts::Provider;
use serde_json::Value;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

const POLL_S: f64 = 4.0;
/// The longest wait after failed lists.
const MAX_RETRY_S: f64 = 120.0;

#[derive(Default)]
pub struct CodexAuth {
    next: Option<f64>,
    baselines: BTreeMap<String, AuthState>,
    inflight: bool,
    /// The account group's list reads out when the poll asked.
    asked_at: u64,
    failures: u32,
    /// Chats a logout marked.
    marks: BTreeMap<String, Mark>,
}

/// The wait before the next list: 4 s, doubled per failure in a row.
fn wait_after(failures: u32) -> f64 {
    (POLL_S * f64::from(1u32 << failures.min(5))).min(MAX_RETRY_S)
}

struct AppScope<'a>(&'a State);

impl Scope for AppScope<'_> {
    fn config_of(&self, session_id: &str) -> Option<String> {
        self.0.chat_config_id(session_id)
    }

    fn project_of(&self, session_id: &str) -> Option<String> {
        let acp = &self.0.session.chat.acp;
        acp.session_project_id(session_id)
            .map(str::to_owned)
            .or_else(|| self.0.project_of(&Host::Chat(session_id.to_owned())).filter(|p| !p.is_empty()))
    }

    fn project_at(&self, cwd: &str) -> Option<String> {
        let clean = |path: &str| path.trim().replace('\\', "/").trim_end_matches('/').to_owned();
        let target = clean(cwd);
        if target.is_empty() {
            return None;
        }
        let mut best: Option<(usize, &str)> = None;
        for project in &self.0.session.projects.store.projects {
            if project.client.worktrees.iter().flatten().any(|w| clean(&w.path) == target) {
                return Some(project.id.clone());
            }
            let Some(root) = project.path.as_deref().map(clean).filter(|r| !r.is_empty()) else { continue };
            let inside = target == root || target.strip_prefix(root.as_str()).is_some_and(|rest| rest.starts_with('/'));
            if inside && best.is_none_or(|(len, _)| root.len() > len) {
                best = Some((root.len(), &project.id));
            }
        }
        best.map(|(_, id)| id.to_owned())
    }

    fn fixed(&self, project_id: &str) -> bool {
        let s = self.0;
        let own = s
            .session
            .composer
            .agents
            .iter()
            .find(|agent| watch::is_managed(&agent.id))
            .and_then(|agent| agent.raw.pointer("/env/CODEX_HOME"))
            .and_then(Value::as_str);
        let project = s
            .session
            .projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.client.env_vars.as_ref()?.iter().find(|item| item.key == "CODEX_HOME"))
            .map(|item| item.value.as_str());
        watch::fixes_home(own) || watch::fixes_home(project)
    }
}

impl State {
    fn codex_auth_wanted(&self) -> bool {
        let acp = &self.session.chat.acp;
        let scope = AppScope(self);
        acp.codex_marked_chats().next().is_some()
            || acp.codex_auth_errors().any(|cwd| scope.project_at(cwd).is_some_and(|p| !scope.fixed(&p)))
            || !acp.codex_live_agents(&scope).is_empty()
    }

    /// The poll. It runs while something waits on a Codex login.
    pub(crate) fn codex_auth_tick(&mut self, now: f64) -> Option<f64> {
        if self.codex_auth.inflight {
            return None;
        }
        if !self.codex_auth_wanted() {
            if self.codex_auth.next.take().is_some() {
                log::debug!("[acp.codexCliAuth] no Codex agent runs; the login poll rests");
            }
            // A later agent starts from a fresh sample.
            self.codex_auth.baselines.clear();
            self.codex_auth.marks.clear();
            self.codex_auth.failures = 0;
            return None;
        }
        let due = *self.codex_auth.next.get_or_insert(now);
        if due > now {
            return Some(due);
        }
        self.codex_auth.inflight = true;
        self.codex_auth.asked_at = self.account_group(Provider::Codex).list_asked;
        self.call(WsRequestType::ListCodexAccounts, serde_json::json!({}), Pending::CodexAuth);
        None
    }

    /// A new link never answers a list that was already in flight, so the next tick asks again.
    pub(crate) fn codex_auth_reconnected(&mut self) {
        self.codex_auth.inflight = false;
        self.codex_auth.next = None;
        self.codex_auth.failures = 0;
    }

    pub(crate) fn codex_auth_listed(&mut self, result: Result<Option<Value>, WsError>) {
        self.codex_auth.inflight = false;
        let snapshot = match result {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => return self.codex_auth_failed(),
            Err(error) => {
                log::warn!("[acp.codexCliAuth] Codex account list failed: {}", error.message);
                return self.codex_auth_failed();
            }
        };
        self.codex_auth.failures = 0;
        self.codex_auth.next = Some(self.now + POLL_S);
        // The host signs the Account out before it removes it: that is no logout to act on.
        if self.accounts_ui.remove_busy {
            return;
        }
        self.codex_auth_refresh(&snapshot);

        let acp = &self.session.chat.acp;
        let scope = AppScope(self);
        let agents = acp.codex_live_agents(&scope);
        let groups = acp.codex_watch(&snapshot, &scope, &self.codex_auth.marks);
        self.codex_auth.baselines.retain(|id, _| groups.contains_key(id));
        let marked: Vec<&String> = groups.values().flat_map(|g| &g.marked).collect();
        self.codex_auth.marks.retain(|id, _| marked.contains(&id));

        let dialog = self.accounts_ui.sign_in.as_ref().is_some_and(|sign| sign.running());
        for (account_id, group) in groups {
            let Some(next) = watch::login_of(&snapshot, &account_id) else { continue };
            let busy = dialog
                || self.accounts_signing_in(&account_id)
                || self.session.chat.acp.codex_sign_in_pending(&group.agent_ids);
            let previous = self.codex_auth.baselines.get(&account_id).copied();
            let step = watch::step(previous, next, busy, &group);
            if let Some(recorded) = step.recorded {
                self.codex_auth.baselines.insert(account_id.clone(), recorded);
            }
            if step.clear_marks {
                log::info!("[acp.codexCliAuth] Codex is signed in again; {} chats can continue", group.marked.len());
                self.session.chat.acp.codex_clear_marks(&group.marked);
                for id in &group.marked {
                    self.codex_auth.marks.remove(id);
                }
            }
            if step.action == Action::None {
                continue;
            }
            log::info!("[acp.codexCliAuth] a Codex login changed to {next:?}; restarting the Codex agent");
            if step.action == Action::Logout {
                let marks = self.session.chat.acp.codex_mark_signed_out(&account_id, &agents, &group);
                self.codex_auth.marks.extend(marks);
            }
            for agent_id in &group.agent_ids {
                self.acp_step(Event::KillAgent(agent_id.clone()));
            }
            if step.action == Action::Logout {
                self.codex_auth_show_launcher(&group);
            }
            self.codex_auth_prepare(&group.restarts);
        }
    }

    /// A sign-in from a chat or the picker went through. Its restart runs now, so that a later
    /// sample does not stop the agent the caller starts next.
    pub(crate) fn codex_auth_signed_in(&mut self, account_id: &str) {
        let Some(snapshot) = self.account_group(Provider::Codex).snapshot.clone() else { return };
        let acp = &self.session.chat.acp;
        let Some(group) = acp.codex_watch(&snapshot, &AppScope(self), &self.codex_auth.marks).remove(account_id) else {
            return;
        };
        let previous = self.codex_auth.baselines.insert(account_id.to_owned(), AuthState::SignedIn);
        let step = watch::step(previous, AuthState::SignedIn, false, &group);
        self.session.chat.acp.codex_clear_marks(&group.marked);
        for id in &group.marked {
            self.codex_auth.marks.remove(id);
        }
        if step.action == Action::Login {
            for agent_id in &group.agent_ids {
                self.acp_step(Event::KillAgent(agent_id.clone()));
            }
            self.codex_auth_prepare(&group.restarts);
        }
    }

    fn codex_auth_failed(&mut self) {
        self.codex_auth.failures = self.codex_auth.failures.saturating_add(1);
        self.codex_auth.next = Some(self.now + wait_after(self.codex_auth.failures));
    }

    /// Bring the login states the chips and Settings show up to date.
    fn codex_auth_refresh(&mut self, snapshot: &Value) {
        let asked_at = self.codex_auth.asked_at;
        let group = self.account_group_mut(Provider::Codex);
        // A list asked for since then is newer than this one.
        if group.list_asked != asked_at {
            return;
        }
        let Some(held) = group.snapshot.as_mut() else { return };
        let changed = watch::refresh_logins(held, snapshot);
        if changed.is_empty() {
            return;
        }
        for id in &changed {
            // A signed-out read from before the login would keep the chip signed out.
            if watch::login_of(snapshot, id) == Some(AuthState::SignedIn)
                && group.usage.get(id).is_some_and(|u| u["status"] == "signed_out")
            {
                group.usage.remove(id);
            }
        }
        log::info!("[acp.codexCliAuth] refreshed the login state of {} Codex accounts", changed.len());
        if !group.refreshing {
            self.accounts_usage(Provider::Codex, false);
        }
    }

    fn codex_auth_show_launcher(&mut self, group: &Watched) {
        for session_id in &group.session_ids {
            let tab = format!("chat-{session_id}");
            if let Some(pane) = model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab)
                && pane.active_tab_id.as_deref() == Some(tab.as_str())
            {
                // The chat's own Sign in stays in view.
                if !self.chat_offers_sign_in(session_id) {
                    let pane_id = pane.id.clone();
                    self.session.workspace.show_launcher(&pane_id);
                }
                break;
            }
        }
    }

    fn codex_auth_prepare(&mut self, restarts: &[Restart]) {
        for restart in restarts {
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
