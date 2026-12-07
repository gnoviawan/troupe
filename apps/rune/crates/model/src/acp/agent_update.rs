//! What an agent update and a removed config do to the live state
//! (`agent-update-orchestration.ts` and `deleteAgentConfig` in `slices/config.ts`): the
//! config's warm processes and prepared chats go, so the next chat starts the applied
//! version, while a chat already running keeps its process (and the restart banner says so).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::agent_commands::Killer;
use super::queries::config_id_from_reuse_key;
use super::reuse_key::parse_reuse_key;
use super::types::{Session, SessionStatus};
use super::{Effect, State};

impl State {
    /// The reuse keys of a config's live agents.
    fn config_reuse_keys(&self, config_id: &str) -> Vec<String> {
        self.config_to_live_agent.keys().filter(|key| config_id_from_reuse_key(key) == config_id).cloned().collect()
    }

    /// Prepared, preparing and failed prepare keys of a config, and prepares in flight.
    fn config_prepare_keys(&self, config_id: &str) -> BTreeSet<String> {
        self.prepared_sessions
            .keys()
            .chain(self.preparing_chat_keys.keys())
            .chain(self.prepare_chat_errors.keys())
            .cloned()
            .chain(self.prepare_keys_in_flight())
            .filter(|key| config_id_from_reuse_key(key) == config_id)
            .collect()
    }

    /// Closed sessions and the launcher's unclaimed prepared session do not keep an agent
    /// running; any other session does.
    fn protects_agent(&self, session: &Session) -> bool {
        if session.status == SessionStatus::Closed {
            return false;
        }
        let unclaimed = self.prepared_sessions.values().any(|id| *id == session.id) && self.active_session_id.as_deref() != Some(&session.id);
        !unclaimed
    }

    /// `teardownConfigForUpdate`: the config's reuse keys detach, an agent serving no chat
    /// stops, its prepared chats are dropped and its options cache cleared. A spawn still
    /// in flight lands detached, for its own callers only.
    pub(crate) fn teardown_config_for_update(&mut self, config_id: &str, fx: &mut Vec<Effect>) {
        self.detach_spawns_in_flight(config_id);
        let mut stopped = BTreeSet::new();
        for key in self.config_reuse_keys(config_id) {
            let Some(agent_id) = self.config_to_live_agent.shift_remove(&key).and_then(|v| v.as_str().map(str::to_owned)) else { continue };
            let open = self.sessions.values().any(|s| s.agent_id == agent_id && self.protects_agent(s));
            if !open && stopped.insert(agent_id.clone()) {
                self.kill_agent(agent_id, Killer::Quiet, fx);
            }
        }
        for key in self.config_prepare_keys(config_id) {
            self.cancel_prepared_chat(&key, fx);
        }
        self.agent_options_cache.remove(config_id);
    }

    /// An applied update: the teardown, then the version the next chat runs
    /// (`pendingRestartVersions`, which the chat's restart banner reads).
    pub(crate) fn agent_update_applied(&mut self, config_id: &str, version: &str, fx: &mut Vec<Effect>) {
        self.teardown_config_for_update(config_id, fx);
        self.pending_restart_versions.insert(config_id.to_owned(), json!(version));
    }

    /// `deleteAgentConfig` after its list write: every process of the config stops, its
    /// prepared chats go, and its remembered sign-in method is forgotten.
    pub(crate) fn agent_config_deleted(&mut self, config_id: &str, fx: &mut Vec<Effect>) {
        self.detach_spawns_in_flight(config_id);
        let mut stopped = BTreeSet::new();
        for key in self.config_reuse_keys(config_id) {
            if let Some(agent_id) = self.config_to_live_agent.shift_remove(&key).and_then(|v| v.as_str().map(str::to_owned))
                && stopped.insert(agent_id.clone())
            {
                self.kill_agent(agent_id, Killer::Quiet, fx);
            }
        }
        for key in self.config_prepare_keys(config_id) {
            self.cancel_prepared_chat(&key, fx);
        }
        self.forget_auth_method(config_id, fx);
        self.agent_options_cache.remove(config_id);
    }

    /// `pendingRestartVersionsAfterSpawn`: a chat the user opened on the config now runs
    /// the applied version, so the banner and the Restart action clear.
    pub(crate) fn clear_pending_restart(&mut self, config_id: Option<&str>) {
        if let Some(config_id) = config_id {
            self.pending_restart_versions.remove(config_id);
        }
    }

    /// The config whose current agent this is: the first reuse key that maps to it and
    /// is not detached. A detached agent (an update or new sign-in left it to its own
    /// chats) runs an older launch, so a chat on it does not run the applied version.
    pub(crate) fn current_config_id_for_agent(&self, agent_id: &str) -> Option<String> {
        self.config_to_live_agent
            .iter()
            .find(|(key, live)| live.as_str() == Some(agent_id) && parse_reuse_key(key).detached_agent_id.is_none())
            .map(|(key, _)| config_id_from_reuse_key(key).to_owned())
    }

    /// The version an applied update waits to run on, for a config.
    #[must_use]
    pub fn pending_restart_version(&self, config_id: &str) -> Option<&str> {
        self.pending_restart_versions.get(config_id).and_then(Value::as_str)
    }
}

#[cfg(test)]
#[path = "agent_update_tests.rs"]
mod tests;
