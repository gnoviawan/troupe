//! Kept in memory only: the config carries the project env and the MCP list
//! can carry headers, so neither is written to disk.

use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::v1::schema::McpServer;
use parking_lot::Mutex;

use super::{AcpManager, AgentEntry};
use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::orchestrator::RunId;

/// The spawn inputs of one agent, before the host added credentials.
#[derive(Debug, Clone)]
pub struct AgentLaunch {
    pub config: AgentConfig,
    pub project_id: Option<String>,
    pub claude: ClaudeLaunchAuth,
    pub codex: CodexLaunchAuth,
    pub antigravity: AntigravityLaunchAuth,
}

#[derive(Debug, Clone)]
pub struct LaunchRecipe {
    /// The agent the chat was last opened on.
    pub agent_id: AgentId,
    pub launch: AgentLaunch,
    pub cwd: String,
    /// The client's last MCP list (without the host plan server). A reopen
    /// without one keeps the list from before; `None` when no open sent one.
    pub mcp_servers: Option<Vec<McpServer>>,
    pub additional_directories: Vec<String>,
}

/// The recipes of agents that hold a chat which reopened elsewhere.
pub(super) type EarlierRecipes = Arc<Mutex<HashMap<SessionId, Vec<LaunchRecipe>>>>;

/// What the host keeps about a copy, for the driver that closes it.
#[derive(Clone)]
pub(super) struct LeftCopy {
    pub(super) agents: Arc<Mutex<HashMap<AgentId, AgentEntry>>>,
    pub(super) current: Arc<Mutex<HashMap<SessionId, LaunchRecipe>>>,
    pub(super) earlier: EarlierRecipes,
    /// The runs the agent had started under the chat when the copy closed.
    pub(super) runs: Arc<Mutex<Vec<RunId>>>,
}

impl LeftCopy {
    /// `agent_id` closed its copy of the chat. Called while the driver still
    /// holds the session, so nothing a later reopen there starts is taken.
    pub(super) fn closed(&self, session_id: &SessionId, agent_id: &AgentId) {
        self.drop_recipe(session_id, agent_id);
        if let Some(engine) = crate::acp::orchestrator::installed() {
            *self.runs.lock() = engine.take_left_runs(&session_id.0, agent_id);
        }
    }

    /// Its recipe is not used again, also when it became the chat's own
    /// because the newer agent stopped. The next one is of a live agent.
    fn drop_recipe(&self, session_id: &SessionId, agent_id: &AgentId) {
        // The lock order of `forget_recipes_without_agent`.
        let agents = self.agents.lock();
        let mut current = self.current.lock();
        let mut earlier = self.earlier.lock();
        let mut kept = earlier.remove(session_id).unwrap_or_default();
        kept.retain(|recipe| recipe.agent_id != *agent_id && agents.contains_key(&recipe.agent_id));
        if current
            .get(session_id)
            .is_some_and(|recipe| recipe.agent_id == *agent_id)
        {
            current.remove(session_id);
            if let Some(older) = kept.pop() {
                current.insert(session_id.clone(), older);
            }
        }
        if !kept.is_empty() {
            earlier.insert(session_id.clone(), kept);
        }
    }
}

impl AcpManager {
    pub(super) fn record_agent_launch(&self, agent_id: &AgentId, launch: AgentLaunch) {
        let agents = self.agents.lock();
        let mut launches = self.launches.lock();
        launches.retain(|id, _| agents.contains_key(id));
        if agents.contains_key(agent_id) {
            self.codex_agent.note_live_agent(agent_id, &launch.codex);
            super::claude_status::bind(agent_id, &launch.claude);
            launches.insert(agent_id.clone(), launch);
        }
    }

    pub(super) fn record_launch_recipe(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        cwd: String,
        mcp_servers: Option<Vec<McpServer>>,
        additional_directories: Vec<String>,
    ) {
        let Some(launch) = self.agent_launch(agent_id) else {
            return;
        };
        let mut recipes = self.recipes.lock();
        let session_id = SessionId(session_id.to_string());
        let mcp_servers = mcp_servers.or_else(|| {
            recipes
                .get(&session_id)
                .and_then(|recipe| recipe.mcp_servers.clone())
        });
        recipes.insert(
            session_id,
            LaunchRecipe {
                agent_id: agent_id.clone(),
                launch,
                cwd,
                mcp_servers,
                additional_directories,
            },
        );
    }

    /// Before the chat's recipe is replaced on a reopen: keep the ones of
    /// `still_holding`, the older agents whose copy stayed open, and no other.
    pub(super) fn keep_earlier_recipes(&self, session_id: &SessionId, still_holding: &[AgentId]) {
        let recipes = self.recipes.lock();
        let mut earlier = self.earlier_recipes.lock();
        let mut kept = earlier.remove(session_id).unwrap_or_default();
        kept.extend(recipes.get(session_id).cloned());
        kept.retain(|recipe| still_holding.contains(&recipe.agent_id));
        if !kept.is_empty() {
            earlier.insert(session_id.clone(), kept);
        }
    }

    /// The chat was closed on `agent_id` (`None`: deleted), so the host must
    /// not reopen it. A close on an agent the chat already left (a client
    /// closing the old agent's copy after reopening it elsewhere) drops only
    /// that agent's earlier recipe.
    pub(super) fn forget_launch_recipe(&self, session_id: &str, agent_id: Option<&AgentId>) {
        let session_id = SessionId(session_id.to_string());
        {
            let mut recipes = self.recipes.lock();
            let mut earlier = self.earlier_recipes.lock();
            let current = recipes.get(&session_id).map(|recipe| &recipe.agent_id);
            if agent_id.is_some() && current.is_some() && current != agent_id {
                if let Some(kept) = earlier.get_mut(&session_id) {
                    kept.retain(|recipe| Some(&recipe.agent_id) != agent_id);
                }
                return;
            }
            recipes.remove(&session_id);
            earlier.remove(&session_id);
        }
        if let Some(limit) = self.claude_limit.get() {
            limit.chat_closed(session_id.clone(), agent_id.is_none());
        }
        if let Some(limit) = self.codex_limit.get() {
            limit.chat_closed(session_id.clone(), agent_id.is_none());
        }
        if let Some(limit) = self.antigravity_limit.get() {
            limit.chat_closed(session_id, agent_id.is_none());
        }
    }

    /// Forget the recipes of the chats whose agent is no longer live, except
    /// chats either limit supervisor is holding (`keep_launch_recipe`) until a
    /// reset. Closing a tab does not close its chat, so without this every
    /// chat ever opened would keep its recipe, MCP headers included. A limit
    /// only arrives from a live agent, which recorded the recipe when it
    /// opened the chat. When an older live agent still holds the chat, its
    /// recipe is the chat's again (#3502).
    pub fn forget_recipes_without_agent(&self) {
        let agents = self.agents.lock();
        // Held for the whole prune, so a hold registered now is visible.
        let held = self.kept_recipes.lock();
        let mut recipes = self.recipes.lock();
        let before = recipes.len();
        let mut earlier = self.earlier_recipes.lock();
        recipes.retain(|session_id, recipe| {
            if agents.contains_key(&recipe.agent_id) || held.contains(&session_id.0) {
                return true;
            }
            let Some(kept) = earlier.get_mut(session_id) else {
                return false;
            };
            kept.retain(|older| agents.contains_key(&older.agent_id));
            let Some(older) = kept.pop() else {
                return false;
            };
            log::info!(
                "[acp] the agent of chat {} stopped; agent {} still holds it",
                crate::logging::redact_session_id(&session_id.0),
                older.agent_id
            );
            *recipe = older;
            true
        });
        earlier.retain(|_, kept| {
            kept.retain(|older| agents.contains_key(&older.agent_id));
            !kept.is_empty()
        });
        let forgotten = before - recipes.len();
        if forgotten > 0 {
            log::info!(
                "[acp] forgot the launch recipes of {forgotten} chat(s) whose agent stopped"
            );
        }
    }

    #[must_use]
    pub fn launch_recipe(&self, session_id: &SessionId) -> Option<LaunchRecipe> {
        self.recipes.lock().get(session_id).cloned()
    }

    /// The launch of a live agent; `None` once it stopped or when the host
    /// spawned it for itself.
    #[must_use]
    pub fn agent_launch(&self, agent_id: &AgentId) -> Option<AgentLaunch> {
        let agents = self.agents.lock();
        if !agents.contains_key(agent_id) {
            return None;
        }
        self.launches.lock().get(agent_id).cloned()
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;

#[cfg(test)]
impl AcpManager {
    /// Fixture: the live test agent `agent_id` was launched with `launch` and
    /// holds the chat `session_id`.
    pub(crate) fn record_launch_for_test(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        launch: AgentLaunch,
    ) {
        self.record_agent_launch(agent_id, launch);
        self.record_launch_recipe(agent_id, session_id, "/work".to_string(), None, Vec::new());
    }
}
