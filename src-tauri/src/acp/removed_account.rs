//! The agents that still run on a removed Account. The client that removed
//! it restarts its own chats; the host stops every other agent of that
//! Account, so no client and no host-started chat goes on with it.
//!
//! The host waits before it stops an agent, and waits again after each
//! running turn: a client that restarts the chat itself gets there first, and
//! a running turn ends on its own. Only the agents found at removal stop, so
//! an agent a client started since is never touched.

use std::sync::Arc;
use std::time::Duration;

use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::AgentLaunch;
use crate::acp::AcpManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provider {
    Claude,
    Codex,
    Antigravity,
}

impl Provider {
    fn label(self) -> &'static str {
        match self {
            Self::Claude => "claude-accounts",
            Self::Codex => "codex-accounts",
            Self::Antigravity => "antigravity-accounts",
        }
    }

    fn runs(self, launch: &AgentLaunch, account: &str) -> bool {
        match self {
            Self::Claude => {
                matches!(&launch.claude, ClaudeLaunchAuth::Account(id) if id == account)
            }
            Self::Codex => matches!(&launch.codex, CodexLaunchAuth::Account(id) if id == account),
            Self::Antigravity => {
                matches!(&launch.antigravity, AntigravityLaunchAuth::Account(id) if id == account)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Timing {
    /// How long a client has to restart the chat itself.
    grace: Duration,
    poll: Duration,
}

const TIMING: Timing = Timing {
    grace: Duration::from_secs(10),
    poll: Duration::from_secs(1),
};

/// `account` of `provider` is removed: stop the agents that run on it, in
/// the background. Returns how many there are.
pub(crate) fn retire_agents(acp: &Arc<AcpManager>, provider: Provider, account: &str) -> usize {
    retire_with(acp, provider, account, TIMING)
}

fn retire_with(acp: &Arc<AcpManager>, provider: Provider, account: &str, timing: Timing) -> usize {
    let agents: Vec<AgentId> = acp
        .list_agents()
        .into_iter()
        .filter(|agent| {
            acp.agent_launch(agent)
                .is_some_and(|launch| provider.runs(&launch, account))
        })
        .collect();
    let count = agents.len();
    if count > 0 {
        log::info!(
            "[{}] {count} agent(s) still run on a removed account; they stop once idle",
            provider.label()
        );
    }
    for agent in agents {
        let acp = Arc::downgrade(acp);
        tokio::spawn(async move {
            let mut idle_since = tokio::time::Instant::now();
            loop {
                tokio::time::sleep(timing.poll).await;
                let Some(acp) = acp.upgrade() else { return };
                let Ok(activity) = acp.agent_activity(&agent).await else {
                    log::info!(
                        "[{}] agent {agent} of a removed account is gone already",
                        provider.label()
                    );
                    return;
                };
                // Background commands can run for ever on an Account that
                // is gone, so they do not hold the stop.
                let busy = activity.active_turns
                    + activity.pending_permissions
                    + activity.pending_questions
                    + activity.pending_elicitations
                    + activity.running_subagents
                    + activity.running_orchestrated_runs
                    + activity.reopens_in_flight
                    + activity.unprompted_sessions
                    > 0;
                if busy {
                    idle_since = tokio::time::Instant::now();
                    continue;
                }
                if idle_since.elapsed() < timing.grace {
                    continue;
                }
                for session in acp.agent_session_ids(&agent).await.unwrap_or_default() {
                    let session = SessionId(session);
                    if acp
                        .is_ephemeral_session(&agent, session.clone())
                        .await
                        .unwrap_or(false)
                    {
                        let _ = acp.dispose_ephemeral_session(&agent, session).await;
                    }
                }
                log::info!(
                    "[{}] stopping agent {agent} of a removed account",
                    provider.label()
                );
                if let Err(error) = acp.reap_agent(&agent).await {
                    log::warn!(
                        "[{}] agent {agent} of a removed account did not stop: {error}",
                        provider.label()
                    );
                }
                return;
            }
        });
    }
    count
}

#[cfg(test)]
#[path = "removed_account_tests.rs"]
mod tests;
