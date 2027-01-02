//! What forking a chat (`acp::session_fork`) needs from the manager: whether
//! an agent can fork, whether the chat is at work, and how to start another
//! process of the chat's agent.

use std::time::Duration;

use agent_client_protocol::v1::schema::{AgentCapabilities, Meta};
use serde_json::{json, Value};

use super::*;
use crate::acp::claude_agent::{ClaudeLaunchAuth, LaunchChat};
use crate::acp::session_fork::ForkSupport;
use crate::acp::session_persistence::SessionMetadata;

/// The key under `capabilities._meta` that tells clients about forking. The
/// typed capabilities have no place for `sessionCapabilities.fork`.
pub(super) const FORK_META_KEY: &str = "troupe/fork";

/// Note on `capabilities` what the raw `initialize` result offers for forking.
pub(super) fn note_fork_support(capabilities: &mut AgentCapabilities, initialized: &Value) {
    let support = ForkSupport::of(initialized);
    // Only an OpenCode behind the host's adapter.
    let adapted = crate::acp::vendor::opencode::adapted(capabilities);
    let opencode = initialized
        .pointer("/agentInfo/name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("opencode"));
    if !support.fork || (opencode && !adapted) {
        return;
    }
    capabilities.meta.get_or_insert_with(Meta::new).insert(
        FORK_META_KEY.to_string(),
        json!({ "supported": true, "atMessage": support.at_message }),
    );
}

pub(crate) enum NoForkLaunch {
    /// The host does not know how to start the chat's agent.
    Unknown,
    NotClaude,
    Failed(String),
}

/// How to start another process of a chat's agent.
pub(crate) struct ForkLaunch {
    /// With the credentials and the Account of the chat.
    pub(crate) config: AgentConfig,
    /// The Account `config` runs on.
    pub(crate) profile: Option<String>,
    pub(crate) project_id: Option<String>,
    pub(crate) init_timeout: Duration,
    pub(crate) open_timeout: Duration,
}

impl ForkLaunch {
    pub(crate) fn is_opencode(&self) -> bool {
        !is_claude_agent_acp(&self.config)
            && crate::acp::vendor::opencode::is_opencode(&self.config)
    }
}

impl AcpManager {
    /// The live agent that holds the chat.
    pub(crate) async fn fork_owner(&self, chat: &SessionId) -> Option<AgentId> {
        if let Some(recipe) = self.launch_recipe(chat) {
            if self
                .owns_session(&recipe.agent_id, chat.clone())
                .await
                .unwrap_or(false)
            {
                return Some(recipe.agent_id);
            }
        }
        crate::acp::chat_turn::live_owner(self, chat).await
    }

    /// Whether a turn of the chat runs or is about to, or its agent works on
    /// its own.
    pub(crate) async fn fork_source_busy(&self, owner: &AgentId, chat: &SessionId) -> bool {
        if self.starting_turns.any_on(owner, &chat.0) {
            return true;
        }
        if self
            .is_turn_active(owner, chat.clone())
            .await
            .unwrap_or(false)
        {
            return true;
        }
        let Ok(tx) = self.command_tx(owner) else {
            return false;
        };
        send_command(&tx, |reply| AcpCommand::WorkingSessionIds { reply })
            .await
            .is_ok_and(|working| working.contains(&chat.0))
    }

    /// Whether the live agent did not offer to fork.
    pub(crate) fn refuses_fork(&self, owner: &AgentId) -> bool {
        self.capabilities(owner).is_ok_and(|caps| {
            !caps
                .meta
                .as_ref()
                .is_some_and(|meta| meta.contains_key(FORK_META_KEY))
        })
    }

    /// The launch of the chat's agent: the one it last ran with, else that of
    /// another agent of its kind in its project, else the one the host knows.
    pub(super) fn fork_config(
        &self,
        chat: &SessionMetadata,
        owner: Option<&AgentId>,
    ) -> Option<(AgentConfig, Option<AgentLaunch>)> {
        let id = SessionId(chat.session_id.clone());
        let launch = owner
            .and_then(|owner| self.agent_launch(owner))
            .or_else(|| self.launch_recipe(&id).map(|recipe| recipe.launch));
        if let Some(launch) = launch {
            return Some((launch.config.clone(), Some(launch)));
        }
        let namespace = chat.stable_agent_namespace.as_deref()?;
        let sibling = self.list_agents().into_iter().find_map(|agent| {
            let launch = self.agent_launch(&agent)?;
            let same = stable_agent_namespace(&launch.config).as_deref() == Some(namespace)
                && launch.project_id == chat.project_id;
            same.then_some(launch.config)
        });
        if let Some(config) = sibling {
            return Some((config, None));
        }
        let key = namespace.strip_prefix("config:")?;
        let known = self.claude_agent.state_dir().and_then(|dir| {
            crate::automation::agents::AgentRegistry::open(
                dir.join(crate::automation::agents::FILE_NAME),
            )
            .resolve_for(key, chat.project_id.as_deref())
        });
        known
            .or_else(|| {
                let engine = crate::acp::orchestrator::installed()?;
                match chat.project_id.as_deref() {
                    Some(project) => engine.launch_config_in(key, project),
                    None => engine.launch_config(key),
                }
            })
            .map(|config| (config, None))
    }

    pub(crate) async fn fork_launch(
        &self,
        chat: &SessionMetadata,
        owner: Option<&AgentId>,
    ) -> Result<ForkLaunch, NoForkLaunch> {
        if self.process_shutdown.load(Ordering::Acquire) {
            return Err(NoForkLaunch::Failed(agent_unavailable(
                "Troupe is shutting down",
            )));
        }
        let (mut config, launch) = self.fork_config(chat, owner).ok_or(NoForkLaunch::Unknown)?;
        if !is_claude_agent_acp(&config) && !crate::acp::vendor::opencode::is_opencode(&config) {
            return Err(NoForkLaunch::NotClaude);
        }
        let project_id = match &launch {
            Some(launch) => launch.project_id.clone(),
            None => chat.project_id.clone(),
        };
        // The Account the live agent runs on, whatever was chosen since.
        let scope = match launch.map(|launch| launch.claude) {
            Some(ClaudeLaunchAuth::Account(account_id)) => LaunchChat::New { account_id },
            _ => LaunchChat::Existing(SessionId(chat.session_id.clone())),
        };
        let (_, claude, _, _) = self
            .prepare_spawn_config(&mut config, project_id.as_deref(), &scope)
            .await
            .map_err(NoForkLaunch::Failed)?;
        Ok(ForkLaunch {
            init_timeout: initialize_timeout(&config),
            open_timeout: session_new_timeout(),
            config,
            profile: match claude {
                ClaudeLaunchAuth::Account(id) => Some(id),
                _ => None,
            },
            project_id,
        })
    }
}

#[cfg(test)]
#[path = "fork_launch_tests.rs"]
mod tests;
