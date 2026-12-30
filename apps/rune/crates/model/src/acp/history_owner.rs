//! A chat opens on the host's agent that already has it, instead of a new one
//! (`adoptHostOwnedAgent` in `acp-store/shared-state.ts`).

use serde_json::{Value, json};

use super::history::{OpenId, SOURCE, text};
use super::{Effect, State, js};

impl State {
    /// The host's agents are here (`adoptHostOwnedAgent`): the one that has the chat keeps it.
    pub(crate) fn on_host_agents(
        &mut self,
        id: OpenId,
        agents: Result<Value, String>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            return self.finish_open(id, None, fx);
        }
        let session_id = open.session_id;
        let agents = agents.unwrap_or_else(|message| {
            fx.push(Effect::warn(
                SOURCE,
                format!("Could not list the host's agents while reopening session {session_id}: {message}"),
            ));
            Value::Null
        });
        let config_id = open.payload.pointer("/metadata/agentConfigId");
        let lists = |agent: &Value, key: &str| {
            let ids = agent.get(key).and_then(Value::as_array);
            ids.is_some_and(|ids| ids.iter().any(|id| *id == json!(session_id)))
        };
        // One that failed here, at its sign-in or in a turn that timed out, can still run: the
        // chat gets a new one.
        let failed = |agent: &Value| {
            text(agent, "id").is_some_and(|id| self.agent_status.get(&id) == Some(&json!("error")))
        };
        let owner = agents
            .as_array()
            .into_iter()
            .flatten()
            .filter(|agent| lists(agent, "ownsSession") && !failed(agent))
            .min_by_key(|agent| agent.get("configId") != config_id);
        if let Some(owner) = owner
            && let Some(agent_id) = text(owner, "id")
        {
            fx.push(Effect::info(
                SOURCE,
                format!("Reusing host agent {agent_id} that owns session {session_id} instead of starting another"),
            ));
            let capabilities = owner.get("capabilities").cloned().unwrap_or(Value::Null);
            self.agents
                .entry(agent_id.clone())
                .or_insert_with(|| json!({ "id": agent_id, "capabilities": capabilities }));
            self.agent_status.insert(agent_id.clone(), json!("connected"));
            let chats = owner.get("ownsSession").and_then(Value::as_array).into_iter().flatten();
            let chats = chats.filter_map(|id| id.as_str().map(str::to_owned)).collect();
            self.book.adopted_chats.insert(agent_id.clone(), chats);
            let revision = owner.pointer("/backgroundCommands/revision").and_then(Value::as_f64).unwrap_or(0.0);
            let commands = owner.pointer("/backgroundCommands/sessions").and_then(|all| all.get(&session_id));
            // A report that came during the read can be newer than the list.
            let reports = self.book.host_reports.get(&(session_id.clone(), agent_id.clone()));
            let working = reports
                .and_then(|reports| reports.working)
                .filter(|(_, seq)| *seq > open.report_seq)
                .map_or_else(|| lists(owner, "workingSessions"), |(working, _)| working);
            let reported = reports
                .and_then(|reports| reports.background_commands.as_ref())
                .filter(|(list, _)| js::finite(list.get("revision")).is_some_and(|held| held >= revision));
            let mut commands = reported.map_or_else(
                || json!({ "revision": revision, "commands": commands.cloned().unwrap_or_else(|| json!([])) }),
                |(list, _)| list.clone(),
            );
            commands["agentId"] = json!(agent_id);
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.agent_working = Some(working);
                session.background_commands = Some(commands);
            }
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                open.owner = Some(agent_id);
            }
        }
        self.find_history_agent(id, fx);
    }
}
