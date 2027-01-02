//! `applyRemovedClaudeAccount` (and its twins): after an Account is removed, the chats that ran
//! on it restart on the Account they resolve to now. That covers the chats of the Projects
//! that chose it, of the Projects that followed it as the Default, and the chats that had it
//! as their own. The host stops the agents left on it after a while, so a chat whose agent is
//! already gone only reopens.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use model::acp::types::SessionStatus;
use model::settings::account_chip as chip;
use model::settings::accounts::Provider;
use serde_json::{Value, json};

use super::{Phase, is_open};
use crate::State;
use crate::settings_accounts::Target;

/// What ran on the Account when its removal was asked for.
pub(crate) struct Removal {
    provider: Provider,
    account: String,
    /// Projects that followed the Account as the Default.
    followers: BTreeSet<String>,
    /// Open chats on the Account, with their agent.
    chats: BTreeMap<String, String>,
}

fn ids(reply: Option<&Value>, key: &str) -> BTreeSet<String> {
    reply.and_then(|r| r.get(key)).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn mapped_to(snapshot: &Value, key: &str, account: &str) -> BTreeSet<String> {
    let map = snapshot.get(key).and_then(Value::as_object);
    map.into_iter().flatten().filter(|(_, id)| id.as_str() == Some(account)).map(|(k, _)| k.clone()).collect()
}

impl State {
    /// The open chats of `provider`: (chat, project, agent).
    fn provider_chats(&self, provider: Provider) -> Vec<(String, String, String)> {
        let config = chip::config_for(provider);
        self.session
            .chat
            .acp
            .sessions
            .values()
            .filter(|s| is_open(s.status) && self.chat_config_id(&s.id).as_deref() == Some(config))
            .map(|s| (s.id.clone(), s.rest.get("projectId").and_then(Value::as_str).unwrap_or_default().to_owned(), s.agent_id.clone()))
            .collect()
    }

    pub(crate) fn account_removal_begins(&mut self, target: &Target) {
        // The host stops a Codex Account's agents before it answers.
        if target.provider == Provider::Codex {
            return self.codex_removal_begins(target);
        }
        let Some(snapshot) = self.account_group(target.provider).snapshot.clone() else {
            self.session.composer.account_chips.lifecycle.removal = None;
            return;
        };
        let live = self.provider_chats(target.provider);
        let mut followers = BTreeSet::new();
        if snapshot.get("defaultAccountId").and_then(Value::as_str) == Some(target.id.as_str()) {
            let listed = self.session.projects.store.projects.iter().map(|p| p.id.clone());
            let used = live.iter().map(|(_, project, _)| project.clone());
            followers = listed.chain(used).filter(|p| !p.is_empty() && chip::project_choice(&snapshot, p).is_none()).collect();
        }
        let chats = live
            .into_iter()
            .filter(|(id, project, _)| chip::account_for(&snapshot, project, Some(id)).as_deref() == Some(target.id.as_str()))
            .map(|(id, _, agent)| (id, agent))
            .collect();
        self.session.composer.account_chips.lifecycle.removal =
            Some(Removal { provider: target.provider, account: target.id.clone(), followers, chats });
    }

    pub(crate) fn account_removed(&mut self, target: &Target, reply: Option<&Value>) {
        if target.provider == Provider::Codex {
            return self.codex_removed(target, reply);
        }
        let provider = target.provider;
        let config = chip::config_for(provider);
        let before = self.session.composer.account_chips.lifecycle.removal.take().filter(|r| r.provider == provider && r.account == target.id);
        let (followers, chats) = before.map(|r| (r.followers, r.chats)).unwrap_or_default();
        let mut projects = ids(reply, "movedProjectIds");
        projects.extend(followers);
        let mut own = ids(reply, "movedChatIds");

        // The list held here forgets the Account now, so the moved chats follow their Project.
        if let Some(snapshot) = self.account_group_mut(provider).snapshot.as_mut() {
            own.extend(mapped_to(snapshot, "chatAccounts", &target.id));
            projects.extend(mapped_to(snapshot, "projectAccounts", &target.id));
            for key in ["chatAccounts", "projectAccounts"] {
                if let Some(map) = snapshot.get_mut(key).and_then(Value::as_object_mut) {
                    map.retain(|_, id| id.as_str() != Some(target.id.as_str()));
                }
            }
            let fallback = snapshot.get("accounts").and_then(Value::as_array).and_then(|all| {
                all.iter().find(|a| a.get("builtin") == Some(&json!(true))).and_then(|a| a.get("id")).cloned()
            });
            if snapshot.get("defaultAccountId").and_then(Value::as_str) == Some(target.id.as_str())
                && let Some(fallback) = fallback
            {
                snapshot["defaultAccountId"] = fallback;
            }
        }
        let group = self.account_group_mut(provider);
        group.acked_chats.retain(|(_, _, id)| id.as_deref() != Some(target.id.as_str()));
        for id in &own {
            self.session.chat.acp.book.own_account_chats.remove(id);
        }

        log::info!("[composer.accounts] {} account removed; restarting chats of {} projects and {} chats that ran it as their own", provider.id(), projects.len(), own.len());
        for project in &projects {
            self.acp_step(Event::RenewAgentCredentials(config.to_owned(), project.clone()));
            self.apply_project_account(provider, project);
        }
        for id in &own {
            let acp = &self.session.chat.acp;
            let Some(session) = acp.sessions.get(id) else { continue };
            let project = session.rest.get("projectId").and_then(Value::as_str).unwrap_or_default();
            if is_open(session.status) && !projects.contains(project) {
                self.restart_chat(id, None);
            }
        }
        for (id, agent) in chats {
            let acp = &self.session.chat.acp;
            let Some(session) = acp.sessions.get(&id) else { continue };
            let stopped = session.status == SessionStatus::Closed && session.agent_id == agent;
            let ui = &mut self.session.composer.account_chips;
            if stopped && acp.book.open_chat_tabs.contains(&id) && !ui.restarts.contains_key(&id) {
                ui.restarts.insert(id.clone(), super::Restart::new(Phase::LateClose, None));
            } else if ui.restarts.get(&id).is_some_and(|r| r.phase == Phase::WaitIdle) {
                ui.lifecycle.retired.insert(id, agent);
            }
        }
    }

    /// The host stopped the agent of a chat that waited to leave a removed Account.
    pub(super) fn retired_agent_stopped(&mut self, session: &str, status: Option<SessionStatus>) -> bool {
        if status != Some(SessionStatus::Closed) {
            return false;
        }
        let Some(agent) = self.session.composer.account_chips.lifecycle.retired.remove(session) else { return false };
        let same = self.session.chat.acp.sessions.get(session).is_some_and(|s| s.agent_id == agent);
        if same {
            log::info!("[composer.accounts] the host stopped the agent of a removed account; reopening its chat");
        }
        same
    }
}
