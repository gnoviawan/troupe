//! A chat opens on the host's agent that already has it, instead of a new one
//! (`adoptHostOwnedAgent` in `acp-store/shared-state.ts`).

use serde_json::{Value, json};

use super::history::{OpenId, SOURCE, text};
use super::reuse_key::agent_reuse_key;
use super::spawn_env::resolve_spawn_project;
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
        let of_crew = open.of_crew();
        let session_id = open.session_id;
        let agents = agents.unwrap_or_else(|message| {
            fx.push(Effect::warn(
                SOURCE,
                format!("Could not list the host's agents while reopening session {session_id}: {message}"),
            ));
            Value::Null
        });
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.list_failed = !agents.is_array();
        }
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
        // One that went away since, or that is being stopped here, has the chat no longer.
        let leaves = |agent: &Value| {
            text(agent, "id").is_some_and(|id| open.disconnected.contains(&id) || self.book.stopping_agents.contains(&id))
        };
        let owner = agents
            .as_array()
            .into_iter()
            .flatten()
            .filter(|agent| lists(agent, "ownsSession") && !failed(agent) && !leaves(agent))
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
            if of_crew {
                // The host chose its model, which no pick for another chat may change.
                self.book.reopened.keep(&session_id);
                if owner.get("configId") == config_id {
                    self.name_crew_agent(&open.payload["metadata"], &session_id, &agent_id);
                }
            }
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                if of_crew {
                    open.selection = None;
                }
                open.owner = Some(agent_id);
            }
        }
        self.find_history_agent(id, fx);
    }

    /// The host starts the agents of Crew, so nothing here says which agent it is: its name at a
    /// sign-in and the options it is asked for come from this key.
    fn name_crew_agent(&mut self, meta: &Value, session_id: &str, agent_id: &str) {
        let config_id = js::string_of(meta.get("agentConfigId"));
        let cwd = js::string_of(meta.get("cwd"));
        let project = resolve_spawn_project(&self.book.projects, cwd.trim(), meta["projectId"].as_str());
        let project_id = project.as_ref().and_then(|project| project["id"].as_str());
        let scope = self.book.own_account_chats.contains(session_id).then_some(session_id);
        let key = agent_reuse_key(&config_id, cwd.trim(), project_id, scope);
        self.config_to_live_agent.insert(key, json!(agent_id));
    }

    /// A disconnect that arrives while the host is asked wins over its answer.
    pub(crate) fn note_history_owner_disconnected(&mut self, agent_id: &str) {
        for open in self.book.history.opens.values_mut() {
            open.disconnected.insert(agent_id.to_owned());
        }
    }
}
