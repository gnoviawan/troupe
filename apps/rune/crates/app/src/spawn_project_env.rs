//! A project's environment variables reach the agents started for it, under the agent
//! config's own env. The host also gets both halves apart, so an agent it starts later in
//! that project gets the same env. Values are never logged.

use serde_json::{Value, json};

use crate::State;

/// The project envs the model holds.
#[derive(Default)]
pub(crate) struct Sent(Vec<Value>);

impl State {
    pub(super) fn sync_project_envs(&mut self) {
        let held = &self.session.composer.account_chips.lifecycle.env.0;
        let projects = &self.session.projects.store.projects;
        let with_env = || projects.iter().filter(|p| p.client.env_vars.as_ref().is_some_and(|v| !v.is_empty()));
        if held.is_empty() && with_env().next().is_none() {
            return;
        }
        let now: Vec<Value> = with_env()
            .map(|p| {
                let vars: Vec<Value> = crate::palette_launch::project_env(self, p).into_iter().map(|(key, value)| json!({ "key": key, "value": value })).collect();
                json!({ "id": p.id, "envVars": vars })
            })
            .collect();
        if now != *held {
            log::info!("[chat] {} project(s) give their agents env", now.len());
            self.session.chat.acp.set_project_envs(now.clone());
            self.session.composer.account_chips.lifecycle.env.0 = now;
        }
    }

    /// Adds the env's two halves to a `spawn_agent` payload. `merge` also puts the merged env
    /// on a payload the app built itself.
    pub(crate) fn with_project_env(&mut self, mut spawn: Value, merge: bool) -> Value {
        self.sync_project_envs();
        let (Some(config), Some(project)) = (spawn["config"]["configId"].as_str(), spawn["projectId"].as_str()) else { return spawn };
        let acp = &self.session.chat.acp;
        let Some((own, project_env)) = acp.spawn_env_split(config, project) else { return spawn };
        let merged = Value::Object(acp.merged_spawn_env(config, project).unwrap_or_default());
        if merge {
            spawn["config"]["env"] = merged;
        } else if spawn["config"]["env"] != merged {
            // The env changed since the model built this spawn.
            return spawn;
        }
        spawn["agentEnv"] = Value::Object(own);
        spawn["projectEnv"] = Value::Object(project_env);
        spawn
    }
}
