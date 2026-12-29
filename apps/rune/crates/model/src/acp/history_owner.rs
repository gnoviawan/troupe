//! Adopt a host-started session before considering a new process or a resume.

use serde_json::{json, Value};

use super::ensure::{Caller, EnsureOptions, Holder};
use super::history::OpenId;
use super::reuse_key::agent_reuse_key;
use super::spawn_env::{find_stored_agent_config, resolve_spawn_project};
use super::{js, Effect, State};

const SOURCE: &str = "acp.openHistorySession.hostOwner";

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

impl State {
    pub(crate) fn find_history_agent(&mut self, id: OpenId, fx: &mut Vec<Effect>) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            return self.finish_open(id, None, fx);
        }
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.report_seq = self.book.report_seq;
        }
        let meta = &open.payload["metadata"];
        // An idle chat of Code asks nobody: opening it again puts it back on its own model.
        let asks = !open.options.force_new_agent
            && (open.turn_live || open.owner_refused || meta["crew"] == json!(true))
            && text(meta, "agentConfigId").is_some()
            && text(meta, "cwd").is_some_and(|cwd| !cwd.trim().is_empty());
        if asks || open.options.attach_only {
            fx.push(Effect::ListHostAgents { open: id });
        } else {
            self.finish_history_owner_lookup(id, false, false, fx);
        }
    }

    /// A disconnect received while the read was in flight must win over its reply.
    pub(crate) fn note_history_owner_disconnected(&mut self, agent_id: &str) {
        for open in self.book.history.opens.values_mut() {
            open.disconnected.insert(agent_id.to_owned());
        }
    }

    pub(crate) fn on_history_owners(
        &mut self,
        id: OpenId,
        result: Result<Value, String>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            return self.finish_open(id, None, fx);
        }
        let summaries = match result {
            Ok(Value::Array(entries)) => entries,
            other => {
                let reason = match other {
                    Err(message) => message,
                    _ => "Invalid host agent listing".into(),
                };
                fx.push(Effect::warn(
                    SOURCE,
                    format!(
                        "Owner lookup failed for session {}: {reason}",
                        open.session_id
                    ),
                ));
                return self.finish_history_owner_lookup(id, false, false, fx);
            }
        };
        let meta = &open.payload["metadata"];
        let config_id = js::string_of(meta.get("agentConfigId"));
        let owns = |entry: &&Value| {
            entry["ownsSession"]
                .as_array()
                .is_some_and(|ids| ids.contains(&json!(open.session_id)))
                && entry["id"]
                    .as_str()
                    .is_some_and(|id| !open.disconnected.contains(id) && !self.book.stopping_agents.contains(id))
        };
        let owner = summaries
            .iter()
            .filter(owns)
            .find(|entry| entry["configId"].as_str() == Some(&config_id))
            .or_else(|| summaries.iter().find(owns));
        let Some(owner) = owner else {
            return self.finish_history_owner_lookup(id, true, false, fx);
        };
        let agent_id = owner["id"].as_str().expect("filtered owner id").to_owned();
        self.agents.entry(agent_id.clone()).or_insert_with(|| json!({
            "id": agent_id, "capabilities": owner.get("capabilities").cloned().unwrap_or(Value::Null)
        }));
        self.agent_status
            .insert(agent_id.clone(), json!("connected"));
        // Ownership wins even on a different config, but that config must not
        // poison future starts' reuse mapping. Project and chat Account scopes
        // come from this chat, never the currently selected project.
        if owner["configId"].as_str() == Some(&config_id) {
            let cwd = js::string_of(meta.get("cwd"));
            let cwd = cwd.trim();
            let project =
                resolve_spawn_project(&self.book.projects, cwd, meta["projectId"].as_str());
            let project_id = project.as_ref().and_then(|p| p["id"].as_str());
            let scope = self
                .book
                .own_account_chats
                .contains(&open.session_id)
                .then_some(open.session_id.as_str());
            let key = agent_reuse_key(&config_id, cwd, project_id, scope);
            self.config_to_live_agent.insert(key, json!(agent_id));
        }
        let reports = self
            .book
            .host_reports
            .get(&(open.session_id.clone(), agent_id.clone()));
        let working = reports
            .and_then(|r| r.working)
            .filter(|(_, seq)| *seq > open.report_seq)
            .map(|(value, _)| value)
            .unwrap_or_else(|| {
                owner["workingSessions"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&json!(open.session_id)))
            });
        let listed_commands = json!({
            "agentId": agent_id,
            "revision": owner.pointer("/backgroundCommands/revision").cloned().unwrap_or(json!(0)),
            "commands": owner.pointer("/backgroundCommands/sessions").and_then(|s| s.get(&open.session_id)).cloned().unwrap_or(json!([]))
        });
        let commands = reports
            .and_then(|r| r.background_commands.as_ref())
            .map(|(value, _)| value)
            .filter(|value| {
                value["revision"].as_f64().unwrap_or(0.0)
                    >= listed_commands["revision"].as_f64().unwrap_or(0.0)
            })
            .map(|value| {
                let mut value = value.clone();
                value["agentId"] = json!(agent_id);
                value
            })
            .unwrap_or(listed_commands);
        if let Some(session) = self.sessions.get_mut(&open.session_id) {
            session.agent_working = Some(working);
            session.background_commands = Some(commands);
        }
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.live_agent = agent_id.clone();
        }
        fx.push(Effect::info(
            SOURCE,
            format!(
                "Adopting host agent {agent_id} for session {}",
                open.session_id
            ),
        ));
        self.finish_history_owner_lookup(id, true, true, fx);
    }

    fn finish_history_owner_lookup(
        &mut self,
        id: OpenId,
        trusted: bool,
        adopted: bool,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        let meta = &open.payload["metadata"];
        // After a refusal it is the agent this open started, which a chat holds and no start reuses.
        let agent_id = if adopted || open.owner_refused {
            open.live_agent.clone()
        } else {
            js::string_of(meta.get("agentId"))
        };
        let owner_connected = adopted
            || (!open.options.force_new_agent
                && !open.owner_refused
                && (!trusted || self.book.desktop)
                && open.turn_live
                && !open.disconnected.contains(&agent_id)
                && self.agent_status.get(&agent_id) == Some(&json!("connected")));
        let queue = self.prompt_queues.get(&open.session_id);
        // A message that waits for the chat needs an agent after all.
        let only_attaches = open.options.attach_only && queue.is_none_or(Vec::is_empty);
        // Another device added the agent, or the list is still on its way.
        if !owner_connected
            && !only_attaches
            && !open.owner_refused
            && !open.configs_read
            && let Some(config_id) = text(meta, "agentConfigId")
            && find_stored_agent_config(&self.agent_configs, &config_id).is_none()
        {
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                open.configs_read = true;
            }
            fx.push(Effect::info(
                "acp.openHistorySession",
                format!(
                    "Agent config {config_id} of session {} is not here; reading the configs again",
                    open.session_id
                ),
            ));
            return fx.push(Effect::ReadAgentConfigs { open: id });
        }
        if (open.turn_live && !owner_connected) || open.options.force_new_agent {
            if open.turn_live {
                fx.push(Effect::warn(
                    "acp.openHistorySession",
                    format!(
                        "Session {} persisted a live turn but no owning agent is connected; clearing the dead turn and reopening normally",
                        open.session_id
                    ),
                ));
            }
            self.clear_dead_turn(&open.session_id);
        }
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.owner_connected = owner_connected;
            open.live_agent = agent_id;
        }
        if only_attaches && !owner_connected {
            return self.finish_open(id, None, fx);
        }
        match (
            owner_connected,
            text(meta, "agentConfigId"),
            text(meta, "cwd"),
        ) {
            (false, Some(config_id), Some(cwd)) if !open.owner_refused => {
                let options = EnsureOptions {
                    silent: true,
                    surface_definite: true,
                    project_id: text(meta, "projectId"),
                    session_id: self
                        .book
                        .own_account_chats
                        .contains(&open.session_id)
                        .then(|| open.session_id.clone()),
                    holder: Some(Holder::Chat),
                    ..EnsureOptions::default()
                };
                self.ensure_live_agent(&config_id, &cwd, options, Caller::HistoryOpen(id), fx);
            }
            _ => self.reopen_history(id, fx),
        }
    }
}
