//! After a Codex Account is removed, the chats that ran on it move to the Account they resolve
//! to now (`applyRemovedCodexAccount`). `account_removal` does this for the other providers.
//!
//! The host stops a Codex Account's agents before it answers the removal, so their chats are
//! often closed, and their reuse keys gone, when the reply lands. What ran is therefore noted
//! before the request goes out. The restart itself starts only on the reply, when the host has
//! deleted the Account. A chat noted here reopens whether its stop arrived before the reply or
//! arrives after it.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::types::SessionStatus;
use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::settings::account_chip as chip;
use serde_json::{Value, json};

use super::{Phase, Restart, is_open};
use crate::State;
use crate::composer::Host;
use crate::settings_accounts::Target;

#[derive(Default)]
pub(crate) struct Removals {
    /// What ran when the removal in flight was asked for.
    pending: Option<Before>,
    /// Chats to reopen if their agent stops under them.
    armed: BTreeMap<String, Armed>,
}

struct Before {
    target: Target,
    /// The account list before the removal.
    snapshot: Option<Value>,
    /// Open chats of the provider.
    chats: Vec<Chat>,
    /// Chats opening from their history.
    opening: Vec<String>,
    /// Warm slots of the provider: (key, cwd, project).
    warm: Vec<(String, String, String)>,
}

#[derive(Clone)]
struct Chat {
    id: String,
    agent: String,
    project: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Armed {
    /// The chat ran on this agent.
    Ran(String),
    /// The chat was opening from its history.
    Opening { config: &'static str, projects: BTreeSet<String>, own: bool },
}

fn ids(reply: Option<&Value>, key: &str) -> BTreeSet<String> {
    reply
        .and_then(|r| r.get(key))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The keys of `map` in `snapshot` whose value is `account`.
fn choosing(snapshot: &Value, map: &str, account: &str) -> BTreeSet<String> {
    snapshot
        .get(map)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, id)| id.as_str() == Some(account))
        .map(|(key, _)| key.clone())
        .collect()
}

/// `snapshot` as the host leaves it after removing `account`.
fn without(snapshot: &mut Value, account: &str) {
    let builtin = snapshot["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["builtin"] == json!(true))
        .and_then(|a| a["id"].as_str())
        .map(str::to_owned);
    if let Some(rows) = snapshot.get_mut("accounts").and_then(Value::as_array_mut) {
        rows.retain(|a| a["id"].as_str() != Some(account));
    }
    if snapshot["defaultAccountId"].as_str() == Some(account)
        && let Some(builtin) = builtin
    {
        snapshot["defaultAccountId"] = json!(builtin);
    }
    for map in ["projectAccounts", "chatAccounts"] {
        if let Some(map) = snapshot.get_mut(map).and_then(Value::as_object_mut) {
            map.retain(|_, id| id.as_str() != Some(account));
        }
    }
}

impl State {
    fn removal_project(&self, session: &str) -> Option<String> {
        let acp = &self.session.chat.acp;
        acp.sessions
            .get(session)
            .and_then(|s| s.rest.get("projectId"))
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .or_else(|| acp.session_project_id(session).map(str::to_owned))
            .or_else(|| self.project_of(&Host::Chat(session.to_owned())).filter(|p| !p.is_empty()))
    }

    /// Note what runs on the provider before the removal goes to the host.
    pub(super) fn codex_removal_begins(&mut self, target: &Target) {
        let config = chip::config_for(target.provider);
        let acp = &self.session.chat.acp;
        let chats = acp
            .sessions
            .values()
            .filter(|s| is_open(s.status) && !s.agent_id.is_empty())
            .filter(|s| !acp.is_ephemeral_session(&s.id) && !acp.is_failed_launch(&s.id))
            .filter(|s| self.chat_config_id(&s.id).as_deref() == Some(config))
            .filter_map(|s| Some(Chat { id: s.id.clone(), agent: s.agent_id.clone(), project: self.removal_project(&s.id)? }))
            .collect();
        let opening = acp.history_opening_ids().map(str::to_owned).collect();
        let warm = acp
            .prepared_sessions
            .iter()
            .filter_map(|(key, session)| {
                let mut parts = key.split('\0');
                let (id, cwd) = (parts.next()?, parts.next()?);
                // As `apply_project_account`: a slot prepared for an MCP set stays.
                if id != config || cwd.is_empty() || parts.next().is_some_and(|mcp| !mcp.is_empty()) {
                    return None;
                }
                Some((key.clone(), cwd.to_owned(), self.removal_project(session)?))
            })
            .collect();
        let snapshot = self.account_group(target.provider).snapshot.clone();
        self.session.composer.account_chips.removals.pending =
            Some(Before { target: target.clone(), snapshot, chats, opening, warm });
    }

    fn take_removal(&mut self, target: &Target) -> Before {
        match self.session.composer.account_chips.removals.pending.take() {
            Some(before) if before.target == *target => before,
            _ => Before {
                target: target.clone(),
                snapshot: self.account_group(target.provider).snapshot.clone(),
                chats: Vec::new(),
                opening: Vec::new(),
                warm: Vec::new(),
            },
        }
    }

    /// The host refused or failed the removal. Chats whose agent it stopped meanwhile reopen.
    pub(crate) fn account_removal_failed(&mut self, target: &Target) {
        let before = self.take_removal(target);
        let Some(snapshot) = before.snapshot.as_ref() else { return };
        for chat in before.chats {
            let ran_on = chip::account_for(snapshot, &chat.project, Some(&chat.id));
            let stopped = self
                .session
                .chat
                .acp
                .sessions
                .get(&chat.id)
                .is_some_and(|s| s.status == SessionStatus::Closed && s.agent_id == chat.agent);
            if stopped && ran_on.as_deref() == Some(target.id.as_str()) {
                self.session.composer.account_chips.removals.armed.insert(chat.id, Armed::Ran(chat.agent));
            }
        }
        self.removal_reopen_stopped(self.now);
    }

    /// The host removed the Account: restart what ran on it.
    pub(super) fn codex_removed(&mut self, target: &Target, reply: Option<&Value>) {
        let before = self.take_removal(target);
        let (provider, account) = (target.provider, target.id.as_str());
        let config = chip::config_for(provider);
        let mut projects = ids(reply, "movedProjectIds");
        let mut moved = ids(reply, "movedChatIds");
        if let Some(snapshot) = before.snapshot.as_ref() {
            // An Account another client removed first answers empty lists.
            if projects.is_empty() && moved.is_empty() {
                projects = choosing(snapshot, "projectAccounts", account);
                moved = choosing(snapshot, "chatAccounts", account);
            }
            if snapshot["defaultAccountId"].as_str() == Some(account) {
                let known = self.session.projects.store.projects.iter().map(|p| p.id.clone());
                let seen = before.chats.iter().map(|c| c.project.clone()).chain(before.warm.iter().map(|w| w.2.clone()));
                projects.extend(known.chain(seen).filter(|p| chip::project_choice(snapshot, p).is_none()));
            }
        }

        // The moved chats follow their Project now, so the Project's restart takes them.
        let group = self.account_group_mut(provider);
        for chat in &moved {
            group.ack_chat(chat, None);
        }
        if let Some(snapshot) = group.snapshot.as_mut() {
            without(snapshot, account);
        }
        for chat in &moved {
            self.note_own_account(chat, false);
        }
        let own = self.session.chat.acp.book.own_account_chats.clone();

        let mut alone = 0;
        for project in &projects {
            // An agent spawned before the removal must not take the reopened chats.
            self.acp_step(Event::RenewAgentCredentials(config.to_owned(), project.clone()));
            self.apply_project_account(provider, project);
        }
        for id in &moved {
            let project = before
                .chats
                .iter()
                .find(|c| c.id == *id)
                .map(|c| c.project.clone())
                .or_else(|| self.removal_project(id));
            let Some(project) = project else { continue };
            if projects.contains(&project) {
                continue;
            }
            alone += 1;
            if self.session.chat.acp.sessions.get(id).is_some_and(|s| is_open(s.status)) {
                self.restart_chat(id, None);
            }
        }

        let affected = |id: &str, project: &str| moved.contains(id) || (projects.contains(project) && !own.contains(id));
        let mut armed = Vec::new();
        for chat in &before.chats {
            if affected(&chat.id, &chat.project) {
                armed.push((chat.id.clone(), Armed::Ran(chat.agent.clone())));
            }
        }
        // Chats that opened while the removal ran.
        let acp = &self.session.chat.acp;
        for s in acp.sessions.values().filter(|s| is_open(s.status) && !s.agent_id.is_empty()) {
            if before.chats.iter().any(|c| c.id == s.id)
                || acp.is_ephemeral_session(&s.id)
                || self.chat_config_id(&s.id).as_deref() != Some(config)
            {
                continue;
            }
            if self.removal_project(&s.id).is_some_and(|p| affected(&s.id, &p)) {
                armed.push((s.id.clone(), Armed::Ran(s.agent_id.clone())));
            }
        }
        let opening: BTreeSet<String> = before.opening.iter().cloned().chain(acp.history_opening_ids().map(str::to_owned)).collect();
        for id in opening {
            let mine = moved.contains(&id);
            if !armed.iter().any(|(a, _)| *a == id) && (mine || (!projects.is_empty() && !own.contains(&id))) {
                armed.push((id, Armed::Opening { config, projects: projects.clone(), own: mine }));
            }
        }
        log::info!(
            "[settings.Accounts] {} account removed; restarting chats of {} projects and {alone} chats that ran it as their own",
            provider.id(),
            projects.len()
        );
        for (id, armed) in armed {
            let ui = &mut self.session.composer.account_chips;
            match ui.restarts.get_mut(&id) {
                // A reopen that began before the removal may land on the old Account.
                Some(r) if matches!(r.phase, Phase::Reopening(_)) => r.again = true,
                _ => {
                    ui.removals.armed.insert(id, armed);
                }
            }
        }
        self.removal_reopen_stopped(self.now);

        // The host's stop took these warm slots before `apply_project_account` saw them.
        for (key, cwd, project) in before.warm {
            let acp = &self.session.chat.acp;
            if !projects.contains(&project) || acp.prepared_sessions.contains_key(&key) || acp.preparing_chat_keys.contains_key(&key) {
                continue;
            }
            let request = PrepareRequest(config.to_owned(), cwd, None, Some(project), Some(PrepareOptions { silent: true }));
            self.acp_step(Event::PrepareChat(request));
        }
    }

    /// Reopen each armed chat whose agent stopped under it. Runs before the restarts step, so a
    /// stop that lands after the reply is caught too.
    pub(super) fn removal_reopen_stopped(&mut self, now: f64) {
        if self.session.composer.account_chips.removals.armed.is_empty() {
            return;
        }
        let armed = std::mem::take(&mut self.session.composer.account_chips.removals.armed);
        for (id, armed) in armed {
            if let Some(keep) = self.removal_step(&id, armed, now) {
                self.session.composer.account_chips.removals.armed.insert(id, keep);
            }
        }
    }

    fn removal_step(&mut self, id: &str, armed: Armed, now: f64) -> Option<Armed> {
        let acp = &self.session.chat.acp;
        if !acp.book.open_chat_tabs.contains(id) {
            return None;
        }
        let phase = self.session.composer.account_chips.restarts.get(id).map(|r| r.phase.clone());
        if matches!(phase, Some(Phase::Closing(_) | Phase::Reopening(_) | Phase::LateClose | Phase::HandingOff(_))) {
            // The restart under way reopens it.
            return None;
        }
        if acp.history_opening(id) || acp.is_reloading(id) || acp.is_retrying_crashed(id) {
            return Some(armed);
        }
        let session = acp.sessions.get(id)?;
        let (status, agent) = (session.status, session.agent_id.clone());
        match armed {
            Armed::Ran(old) if old != agent => None,
            Armed::Ran(old) if is_open(status) => phase.map(|_| Armed::Ran(old)),
            Armed::Ran(_) => {
                self.removal_reopen(id, now);
                None
            }
            Armed::Opening { config, projects, own } => {
                let ours = self.chat_config_id(id).as_deref() == Some(config)
                    && (own || self.removal_project(id).is_some_and(|p| projects.contains(&p)));
                if !ours {
                    return None;
                }
                if is_open(status) {
                    if own {
                        self.restart_chat(id, None);
                    }
                    return self.session.composer.account_chips.restarts.contains_key(id).then_some(Armed::Ran(agent));
                }
                self.removal_reopen(id, now);
                None
            }
        }
    }

    fn removal_reopen(&mut self, id: &str, now: f64) {
        log::info!("[settings.Accounts] reopening a chat whose agent stopped with the removed account");
        let restarts = &mut self.session.composer.account_chips.restarts;
        let restart = restarts.entry(id.to_owned()).or_insert_with(|| Restart::new(Phase::Closing(now), None));
        restart.phase = Phase::Closing(now);
        restart.again = false;
        self.restart_step(id, now);
    }
}

#[cfg(test)]
#[path = "codex_removal_tests.rs"]
mod tests;
